use crate::{Error, Result};

type Decoder = zstd::zstd_safe::DCtx<'static>;

/// Decompression contexts kept between frames. A new one allocates its window, which costs more than decoding a
/// small frame does and makes threads that decode side by side wait for each other.
pub(super) static DECODERS: std::sync::Mutex<Vec<Decoder>> = std::sync::Mutex::new(Vec::new());

/// The largest context that is kept. One that has read a frame with a 1 MiB window, the most the game's archives and
/// ours use, takes about 1.5 MiB; a larger one is freed, or a few mods' frames would leave hundreds of MB held.
pub(super) const KEPT: usize = 2 << 20;

/// The most data a block of a frame holds, and the fewest bytes one takes.
const BLOCK: (u64, u64) = (128 << 10, 3);

/// What `with` makes of a kept context, or of a new one. Whether that worked or not, the context is kept again unless
/// it grew past [`KEPT`]: the reset before its next frame clears what the last one left.
fn decoder<T>(with: impl FnOnce(&mut Decoder) -> std::io::Result<T>) -> std::io::Result<T> {
    let no_memory = || std::io::Error::other("zstd: no memory for a decoder");
    let kept = DECODERS.lock().unwrap_or_else(|e| e.into_inner()).pop();
    let mut ctx = kept.or_else(Decoder::try_create).ok_or_else(no_memory)?;
    ctx.reset(zstd::zstd_safe::ResetDirective::SessionOnly)
        .map_err(|code| std::io::Error::other(zstd::zstd_safe::get_error_name(code)))?;
    let made = with(&mut ctx);
    if ctx.sizeof() <= KEPT {
        DECODERS.lock().unwrap_or_else(|e| e.into_inner()).push(ctx);
    }
    made
}

/// How many bytes `raw` decodes to, read through the end of its frame, without keeping them.
pub(super) fn frame_len(raw: &[u8]) -> std::io::Result<u64> {
    use std::io::Read;
    decoder(|ctx| {
        let mut decoder = zstd::stream::read::Decoder::with_context(raw, ctx);
        let mut buf = vec![0u8; 1 << 16];
        let mut total = 0u64;
        loop {
            match decoder.read(&mut buf)? {
                0 => return Ok(total),
                n => total += n as u64,
            }
        }
    })
}

/// The `size` bytes `raw` decodes to, straight into their place; an error when it decodes to more or fewer.
pub(super) fn unpacked(raw: &[u8], size: u64) -> Result<Vec<u8>> {
    let other = || {
        Error::Format(format!(
            "it does not decode to the {size} byte(s) the index declares"
        ))
    };
    // An index may declare any size: no more is set aside than `raw` could hold.
    let most = (raw.len() as u64 / BLOCK.1 + 1).saturating_mul(BLOCK.0);
    if size > most {
        return Err(other());
    }
    let mut data = Vec::new();
    data.try_reserve_exact(size as usize)
        .map_err(|e| Error::Format(format!("zstd: {e}")))?;
    let made = decoder(|ctx| Ok(ctx.decompress(&mut data, raw)))?;
    match made {
        Ok(n) if n as u64 == size => Ok(data),
        Err(code) if !zstd::zstd_safe::get_error_name(code).contains("too small") => Err(Error::Format(
            format!("zstd: {}", zstd::zstd_safe::get_error_name(code)),
        )),
        _ => Err(other()),
    }
}
