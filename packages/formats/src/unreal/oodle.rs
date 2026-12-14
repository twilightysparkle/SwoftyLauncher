//! Oodle decompression for the game's own paks and containers. Only this module uses the decoder crate, so it can
//! be swapped for another without touching the readers.

use crate::{Error, Result};

pub fn decompress(src: &[u8], size: usize) -> Result<Vec<u8>> {
    let mut out = vec![0; size];
    let n = oozextract::Extractor::new()
        .read_from_slice(src, &mut out)
        .map_err(|e| Error::Format(format!("an Oodle block does not decode: {e}")))?;
    if n != size {
        return Err(Error::Format(format!(
            "an Oodle block gave {n} bytes, expected {size}"
        )));
    }
    Ok(out)
}
