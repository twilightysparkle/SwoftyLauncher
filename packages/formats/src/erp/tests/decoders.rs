use super::*;

use crate::erp::decoders::{DECODERS, KEPT, frame_len, unpacked};

#[test]
fn a_kept_decoder_reads_every_frame_as_a_new_one_does() {
    let small = b"track asset ".repeat(40);
    let large = b"livery ".repeat(1 << 19);
    let frames: Vec<(Vec<u8>, &[u8])> = [&small[..], &large, b""]
        .map(|data| (compress(data).unwrap(), data))
        .into();
    let (good, data) = &frames[0];
    let mut torn = good.clone();
    let end = torn.len() - 5;
    torn[end] ^= 0xff;
    for _ in 0..3 {
        for (raw, data) in &frames {
            assert_eq!(frame_len(raw).unwrap(), data.len() as u64);
            assert_eq!(unpacked(raw, data.len() as u64).unwrap(), *data);
        }
        for bad in [&torn[..], &good[..good.len() / 2], b"no frame"] {
            assert!(frame_len(bad).is_err());
            assert!(unpacked(bad, data.len() as u64).is_err());
        }
    }
}

#[test]
fn a_frame_unpacks_only_to_the_size_the_index_declares() {
    let data = b"track asset ".repeat(40);
    let raw = compress(&data).unwrap();
    let n = data.len() as u64;
    for size in [0, n - 1, n + 1, 1 << 20, u64::MAX] {
        let e = unpacked(&raw, size).unwrap_err().to_string();
        assert!(
            e.contains(&format!("does not decode to the {size} byte(s)")),
            "{e}"
        );
    }
    let two = [raw.clone(), raw].concat();
    assert_eq!(unpacked(&two, 2 * n).unwrap(), data.repeat(2));
}

#[test]
fn a_decoder_that_read_a_large_window_is_not_kept() {
    let data = b"livery ".repeat(3 << 20);
    let frame = |window_log| {
        let mut enc = zstd::Encoder::new(Vec::new(), 3).unwrap();
        enc.window_log(window_log).unwrap();
        std::io::Write::write_all(&mut enc, &data).unwrap();
        enc.finish().unwrap()
    };
    let grown = |raw: &[u8]| {
        let mut ctx = zstd::zstd_safe::DCtx::create();
        let mut decoder = zstd::stream::read::Decoder::with_context(raw, &mut ctx);
        std::io::copy(&mut decoder, &mut std::io::sink()).unwrap();
        drop(decoder);
        ctx.sizeof()
    };
    let (ours, large) = (frame(ZSTD_WINDOW_LOG), frame(24));
    assert!(grown(&ours) <= KEPT && grown(&large) > KEPT);
    for raw in [&large, &ours, &large] {
        assert_eq!(frame_len(raw).unwrap(), data.len() as u64);
        let kept = DECODERS.lock().unwrap_or_else(|e| e.into_inner());
        assert!(kept.iter().all(|ctx| ctx.sizeof() <= KEPT));
    }
}
