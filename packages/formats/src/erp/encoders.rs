use crate::erp::ZSTD_WINDOW_LOG;
use crate::erp::packer::{parallelism, worked};
use crate::{Error, Result};

type Encoder = zstd::zstd_safe::CCtx<'static>;

/// Compression contexts kept between fragments, by level. Setting one up
/// starts a worker thread and allocates its window, which cost as much as
/// compressing a small fragment. A reused context keeps its parameters, so it
/// writes the same bytes as a new one.
pub(super) static ENCODERS: std::sync::Mutex<Vec<(i32, Encoder)>> = std::sync::Mutex::new(Vec::new());

fn zstd_error(code: usize) -> Error {
    Error::Format(format!("zstd: {}", zstd::zstd_safe::get_error_name(code)))
}

/// The settings `zstd -c -<level> --zstd=wlog=20 --stream-size=<n>` compresses
/// with: a checksum, the content size, a 1 MiB window, and the command line's
/// multithreaded path, whose output differs from the single-threaded encoder's
/// on large inputs. That path cuts a frame into jobs by size alone, so its
/// output is the same for any number of workers; more workers only finish a
/// frame of several jobs sooner.
fn encoder(level: i32) -> Result<Encoder> {
    use zstd::zstd_safe::CParameter;
    let mut ctx =
        Encoder::try_create().ok_or_else(|| Error::Format("zstd: no memory for an encoder".into()))?;
    for p in [
        CParameter::CompressionLevel(level),
        CParameter::WindowLog(ZSTD_WINDOW_LOG),
        CParameter::ContentSizeFlag(true),
        CParameter::ChecksumFlag(true),
        CParameter::NbWorkers(parallelism() as u32),
    ] {
        ctx.set_parameter(p).map_err(zstd_error)?;
    }
    Ok(ctx)
}

/// Compresses `data`, and compresses it once more with a new encoder when the frame does not decode back to
/// all of it; a frame that still does not fails.
pub(super) fn encode(data: &[u8], level: i32) -> Result<Vec<u8>> {
    encode_checked(data, level, |out| {
        crate::erp::decoders::frame_len(out).is_ok_and(|n| n == data.len() as u64)
    })
}

/// [`encode`] with a check of its own of whether a frame is `sound`.
pub(super) fn encode_checked(data: &[u8], level: i32, sound: impl Fn(&[u8]) -> bool) -> Result<Vec<u8>> {
    let out = encode_once(data, level, true)?;
    if sound(&out) {
        return Ok(out);
    }
    let again = encode_once(data, level, false)?;
    match sound(&again) {
        true => Ok(again),
        false => Err(Error::Format(
            "zstd: a compressed frame does not decode back to its data, twice".into(),
        )),
    }
}

fn encode_once(data: &[u8], level: i32, pooled: bool) -> Result<Vec<u8>> {
    use zstd::zstd_safe::{InBuffer, OutBuffer, ResetDirective, zstd_sys::ZSTD_EndDirective};
    worked();
    let reused = {
        let mut pool = ENCODERS.lock().unwrap_or_else(|e| e.into_inner());
        pool.iter()
            .position(|(l, _)| *l == level)
            .map(|i| pool.swap_remove(i).1)
            .filter(|_| pooled)
    };
    let mut ctx = match reused {
        Some(ctx) => ctx,
        None => encoder(level)?,
    };
    ctx.reset(ResetDirective::SessionOnly).map_err(zstd_error)?;
    ctx.set_pledged_src_size(Some(data.len() as u64))
        .map_err(zstd_error)?;
    let mut out: Vec<u8> = Vec::with_capacity(zstd::compress_bound(data.len()) + 64);
    let mut input = InBuffer::around(data);
    // The input goes in first and the frame ends after, as the command line
    // does with a pledged size, so the bytes match the command line's.
    while input.pos() < data.len() {
        if out.capacity() - out.len() < (1 << 16) {
            out.reserve(1 << 16);
        }
        let at = out.len();
        ctx.compress_stream2(
            &mut OutBuffer::around_pos(&mut out, at),
            &mut input,
            ZSTD_EndDirective::ZSTD_e_continue,
        )
        .map_err(zstd_error)?;
    }
    let mut end = InBuffer::around(&[]);
    loop {
        let at = out.len();
        let left = ctx
            .compress_stream2(
                &mut OutBuffer::around_pos(&mut out, at),
                &mut end,
                ZSTD_EndDirective::ZSTD_e_end,
            )
            .map_err(zstd_error)?;
        if left == 0 {
            break;
        }
        out.reserve(left.max(1 << 16));
    }
    ENCODERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((level, ctx));
    Ok(out)
}
