use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Condvar, Mutex};

use crate::erp::encoders::encode;
use crate::erp::file::{ErpFile, open, replace};
use crate::erp::fragment::{Fragment, Payload};
use crate::erp::packer::{parallelism, worked};
use crate::erp::resource::Resource;
use crate::erp::{ZSTD_MAGIC, ZSTD_WINDOW_LOG};
use crate::{Error, Result};

/// The level refitted frames are compressed at: 19 takes minutes for a track, and 12 saves less than 1% over 9.
pub const REFIT_LEVEL: i32 = 9;
/// Raise it when a refit writes other bytes for the same archive, or packs or keeps other frames: a launcher
/// update reuses what an earlier one refitted.
pub const REFIT_VERSION: u32 = 1;
/// The longest zstd frame header: magic, descriptor, window, dictionary id and content size.
const FRAME_HEAD: usize = 18;
/// How much unpacked data is held at a time.
pub const REFIT_BATCH: u64 = 64 << 20;

/// Everything beside an archive that decides what its refit writes.
pub fn refit_stamp() -> String {
    format!(
        "{REFIT_VERSION}|{REFIT_LEVEL}|{ZSTD_WINDOW_LOG}|{}",
        zstd::zstd_safe::version_number()
    )
}

/// What [`ErpFile::refit`] did: how many frames it packed again, and the ones it could not, each with why.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Refit {
    pub fitted: usize,
    pub kept: Vec<String>,
}

/// How far back the frame starting with `head` makes the game's decoder reach: its window, or its content size
/// when that is smaller. None when `head` starts no frame, or one that needs a dictionary.
pub(super) fn reach(head: &[u8]) -> Option<u64> {
    let rest = head.strip_prefix(&ZSTD_MAGIC)?;
    let (&descriptor, mut rest) = rest.split_first()?;
    if descriptor & 3 != 0 {
        return None;
    }
    let single = descriptor & 0x20 != 0;
    let mut window = u64::MAX;
    if !single {
        let (&w, after) = rest.split_first()?;
        let base = 1u64 << (10 + (w >> 3));
        window = base + base / 8 * u64::from(w & 7);
        rest = after;
    }
    let len = match descriptor >> 6 {
        0 => usize::from(single),
        n => 1 << n,
    };
    let mut size = [0u8; 8];
    size[..len].copy_from_slice(rest.get(..len)?);
    let size = u64::from_le_bytes(size) + if len == 2 { 256 } else { 0 };
    Some(if len == 0 { window } else { window.min(size) })
}

/// The data of `f`, packed again within the window the game's own archives keep to; an error says why it can't be.
fn fitted(raw: &[u8], size: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    zstd::stream::read::Decoder::new(raw)?
        .take(size.saturating_add(1))
        .read_to_end(&mut data)?;
    if data.len() as u64 != size {
        return Err(Error::Format(format!(
            "it does not decode to the {size} byte(s) the index declares"
        )));
    }
    let new = encode(&data, REFIT_LEVEL)?;
    match zstd::decode_all(new.as_slice())? == data {
        true => Ok(new),
        false => Err(Error::Format("packed again, it decodes to other data".into())),
    }
}

static ENCODING: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

/// A turn at packing a frame. Archives refitted side by side share [`parallelism`] turns, so their number
/// adds neither to the cores a build takes nor to the frames it holds unpacked.
struct Turn;

impl Turn {
    fn take() -> Self {
        let (taken, freed) = &ENCODING;
        let mut taken = taken.lock().unwrap_or_else(|e| e.into_inner());
        while *taken >= parallelism() {
            taken = freed.wait(taken).unwrap_or_else(|e| e.into_inner());
        }
        *taken += 1;
        Turn
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        *ENCODING.0.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        ENCODING.1.notify_one();
    }
}

/// [`fitted`] for each of `frames`, several at a time, in the same order.
fn fitted_all(frames: &[(Vec<u8>, u64)]) -> Vec<Result<Vec<u8>>> {
    let next = AtomicUsize::new(0);
    let done: Vec<Mutex<Option<Result<Vec<u8>>>>> = frames.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..parallelism().min(frames.len()) {
            s.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Relaxed);
                    let Some((raw, size)) = frames.get(at) else { break };
                    let _turn = Turn::take();
                    *done[at].lock().unwrap_or_else(|e| e.into_inner()) = Some(fitted(raw, *size));
                }
            });
        }
    });
    done.into_iter()
        .map(|slot| {
            slot.into_inner()
                .unwrap_or_else(|e| e.into_inner())
                .expect("every frame is packed")
        })
        .collect()
}

impl ErpFile {
    /// Whether each fragment, in the order the index lists them, is a zstd frame that reaches further back than
    /// [`ZSTD_WINDOW_LOG`]. Reads only the start of each frame.
    fn oversized(&self) -> Result<Vec<bool>> {
        let mut file = open(&self.path)?;
        let frags: Vec<&Fragment> = self.erp.resources.iter().flat_map(|r| &r.fragments).collect();
        let mut by_offset: Vec<usize> = (0..frags.len()).filter(|&i| frags[i].zstd_coded()).collect();
        by_offset.sort_by_key(|&i| frags[i].offset);
        let mut out = vec![false; frags.len()];
        for i in by_offset {
            let (packed, _) = frags[i].stored()?;
            let mut head = Vec::with_capacity(FRAME_HEAD);
            file.seek(SeekFrom::Start(self.data_off.saturating_add(frags[i].offset)))
                .and_then(|_| {
                    (&mut file)
                        .take(packed.min(FRAME_HEAD as u64))
                        .read_to_end(&mut head)
                })
                .map_err(crate::io_at(&self.path))?;
            out[i] = reach(&head).is_some_and(|n| n > 1 << ZSTD_WINDOW_LOG);
        }
        Ok(out)
    }

    /// Whether [`ErpFile::refit`] has a frame to pack again.
    pub fn needs_refit(&self) -> Result<bool> {
        Ok(self.oversized()?.contains(&true))
    }

    /// Writes this archive to `dst` with every zstd frame that reaches further back than [`ZSTD_WINDOW_LOG`]
    /// packed again within it, and all else as it is: the game's stream decoder sets a buffer of that reach
    /// aside for each frame it is reading, inside a fixed heap. Every fragment unpacks to the same data; one that
    /// can't be packed again keeps its frame. Without a frame to pack, `dst` is not written. `go_on` is told before
    /// each batch how many of how many fragments are done, and stops the work, with an error, by returning false.
    pub fn refit(&self, dst: &Path, go_on: &mut dyn FnMut(usize, usize) -> bool) -> Result<Refit> {
        let oversized = self.oversized()?;
        if !oversized.contains(&true) {
            return Ok(Refit::default());
        }
        let tmp = dst.with_extension("erp.tmp");
        let done = self.write_refit(&oversized, &tmp, go_on).and_then(|done| {
            if done.fitted > 0 {
                replace(&tmp, dst).map_err(crate::io_at(dst))?;
            }
            Ok(done)
        });
        if !matches!(&done, Ok(d) if d.fitted > 0) {
            std::fs::remove_file(&tmp).ok();
        }
        done
    }

    /// Writes the archive to `tmp` with the `oversized` fragments packed again: the data first, a batch at a
    /// time, then the index, whose length doesn't change.
    fn write_refit(
        &self,
        oversized: &[bool],
        tmp: &Path,
        go_on: &mut dyn FnMut(usize, usize) -> bool,
    ) -> Result<Refit> {
        let mut done = Refit::default();
        let mut erp = self.erp.clone();
        let head_len = erp.clone().layout()?.len();
        let mut src = open(&self.path)?;
        let mut out = std::io::BufWriter::with_capacity(
            1 << 20,
            std::fs::File::create(tmp).map_err(crate::io_at(tmp))?,
        );
        out.write_all(&vec![0; head_len])?;
        let mut frags: Vec<(&str, &mut Fragment)> = erp
            .resources
            .iter_mut()
            .flat_map(|Resource { name, fragments, .. }| {
                let name = name.as_str();
                fragments.iter_mut().map(move |f| (name, f))
            })
            .collect();
        let mut buf = vec![0; 1 << 20];
        let mut from = 0;
        while from < frags.len() {
            if !go_on(from, frags.len()) {
                return Err(Error::Format("stopped".into()));
            }
            let mut to = from;
            let mut held = 0;
            let mut frames = Vec::new();
            while to < frags.len() && (held < REFIT_BATCH || !oversized[to]) {
                if oversized[to] {
                    let f = &frags[to].1;
                    let raw = self.stored_bytes(&mut src, f)?;
                    held = held.saturating_add(f.size).saturating_add(raw.len() as u64);
                    frames.push((raw, f.size));
                }
                to += 1;
            }
            let mut packed = fitted_all(&frames).into_iter();
            for (big, (name, f)) in oversized[from..to].iter().zip(&mut frags[from..to]) {
                let (len, _) = f.stored()?;
                match big.then(|| packed.next().expect("one for each frame")) {
                    Some(Ok(new)) => {
                        out.write_all(&new)?;
                        f.payload = Payload::Stored {
                            packed: new.len() as u64,
                            raw: Vec::new(),
                        };
                        done.fitted += 1;
                    }
                    other => {
                        if let Some(Err(e)) = other {
                            done.kept.push(format!("{name}: fragment {}: {e}", f.name()));
                        }
                        self.copy_span(&mut src, (self.data_off + f.offset, len), &mut buf, &mut out)?;
                    }
                }
            }
            worked();
            from = to;
        }
        out.flush()?;
        let mut file = out.into_inner().map_err(|e| e.into_error())?;
        let head = erp.layout()?;
        if head.len() != head_len {
            return Err(Error::Format("the index changed its length".into()));
        }
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&head)?;
        Ok(done)
    }

    fn stored_bytes(&self, file: &mut std::fs::File, f: &Fragment) -> Result<Vec<u8>> {
        let (packed, _) = f.stored()?;
        let mut raw = Vec::new();
        file.seek(SeekFrom::Start(self.data_off.saturating_add(f.offset)))
            .and_then(|_| file.take(packed).read_to_end(&mut raw))
            .map_err(crate::io_at(&self.path))?;
        match raw.len() as u64 == packed {
            true => Ok(raw),
            false => Err(crate::io_at(&self.path)(std::io::ErrorKind::UnexpectedEof.into())),
        }
    }
}
