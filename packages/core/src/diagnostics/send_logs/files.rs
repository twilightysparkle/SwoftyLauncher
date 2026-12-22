//! Reading the files a bundle sends: the tail of a log, both ends of one too long to send whole, and whether
//! two files are the same.

use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use crate::diagnostics::known_problems;

use super::{EVIDENCE_KEEP, GAP_NOTE, LOADER_KEEP, WINDOW_KEEP, size};

/// The loader's line for the start of the window stage (native/src/loader/version.c stage_window).
const WINDOW_STAGE: &[u8] = b"] stage: window (";
const SEARCH_CHUNK: u64 = 1 << 20;
const COMPARE_BLOCK: usize = 64 << 10;

/// How much of a log's left-out part is searched: of each line its first `line` bytes, and of each stretch its
/// last `bytes`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Scan {
    pub(super) line: u64,
    pub(super) bytes: u64,
}

pub(super) const SCAN: Scan = Scan {
    line: 64 << 10,
    bytes: 256 << 20,
};

/// What [`Scan`] kept the search for known problems from reading.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Missed {
    pub(super) long_lines: u64,
    pub(super) bytes: u64,
}

impl Missed {
    pub(super) fn note(self) -> Option<String> {
        let mut parts = Vec::new();
        if self.bytes > 0 {
            parts.push(format!("{} not searched for known problems", size(self.bytes)));
        }
        if self.long_lines > 0 {
            parts.push(format!(
                "{} line(s) searched for known problems only at their start",
                self.long_lines
            ));
        }
        (!parts.is_empty()).then(|| parts.join(", "))
    }
}

pub(super) fn read_tail(path: &Path, cap: u64) -> std::io::Result<(Vec<u8>, bool)> {
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    if len <= cap {
        let mut data = Vec::with_capacity(len as usize);
        f.read_to_end(&mut data)?;
        return Ok((data, false));
    }
    f.seek(SeekFrom::Start(len - cap))?;
    let mut data = Vec::with_capacity(cap as usize);
    f.take(cap).read_to_end(&mut data)?;
    if let Some(nl) = data
        .iter()
        .position(|&b| b == b'\n')
        .filter(|&i| i < data.len() / 4)
    {
        data.drain(..=nl);
    }
    Ok((data, true))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Cut {
    None,
    Tail,
    Middle { head: u64, tail: u64 },
    Window { head: u64, window: u64, tail: u64 },
}

pub(super) fn kept_head(path: &Path, cap: u64) -> u64 {
    let name = file_name(path);
    if name.starts_with("loader") && name.ends_with(".log") && cap >= GAP_NOTE * 4 {
        LOADER_KEEP.min(cap / 2)
    } else {
        0
    }
}

#[cfg(test)]
pub(super) fn read_cut(path: &Path, cap: u64, head: u64) -> std::io::Result<(Vec<u8>, Cut)> {
    read_cut_within(path, cap, head, SCAN).map(|(data, cut, _)| (data, cut))
}

pub(super) fn read_cut_within(
    path: &Path,
    cap: u64,
    head: u64,
    scan: Scan,
) -> std::io::Result<(Vec<u8>, Cut, Missed)> {
    let len = std::fs::metadata(path)?.len();
    if len <= cap || head == 0 {
        let (data, cut) = read_tail(path, cap)?;
        let cut = if cut { Cut::Tail } else { Cut::None };
        return Ok((data, cut, Missed::default()));
    }
    let mut data = read_head(path, head)?;
    if let Some(nl) = data.iter().rposition(|&b| b == b'\n') {
        data.truncate(nl + 1);
    } else {
        data.push(b'\n');
    }
    let head = data.len() as u64;
    let rest = cap.saturating_sub(head + GAP_NOTE);
    let room = EVIDENCE_KEEP.min(rest / 4);
    if let Some((at, window)) = window_stage(path, head, len, rest, scan.bytes)? {
        let end = at + window.len() as u64;
        let tail_cap = rest.saturating_sub(window.len() as u64 + GAP_NOTE);
        let (mut tail, _) = read_tail(path, tail_cap)?;
        let mut first = Evidence::default();
        let mut second = Evidence::default();
        first.scan(path, head, at, room, scan)?;
        second.scan(
            path,
            end,
            len - tail.len() as u64,
            room - first.data.len() as u64,
            scan,
        )?;
        if !first.is_empty() || !second.is_empty() {
            let scanned = len - tail.len() as u64;
            tail = read_tail(path, tail_cap.saturating_sub(room + 4 * GAP_NOTE))?.0;
            second.scan(
                path,
                scanned,
                len - tail.len() as u64,
                room - first.data.len() as u64 - second.data.len() as u64,
                scan,
            )?;
        }
        data.extend_from_slice(gap_note(at - head, len).as_bytes());
        first.append_to(&mut data);
        data.extend_from_slice(&window);
        data.extend_from_slice(gap_note(len.saturating_sub(end + tail.len() as u64), len).as_bytes());
        second.append_to(&mut data);
        data.extend_from_slice(&tail);
        let missed = Missed {
            long_lines: first.missed.long_lines + second.missed.long_lines,
            bytes: first.missed.bytes + second.missed.bytes,
        };
        return Ok((
            data,
            Cut::Window {
                head,
                window: window.len() as u64,
                tail: tail.len() as u64,
            },
            missed,
        ));
    }
    let (mut tail, _) = read_tail(path, rest)?;
    let mut kept = Evidence::default();
    kept.scan(path, head, len - tail.len() as u64, room, scan)?;
    if !kept.is_empty() {
        let scanned = len - tail.len() as u64;
        tail = read_tail(path, rest.saturating_sub(room + 2 * GAP_NOTE))?.0;
        kept.scan(
            path,
            scanned,
            len - tail.len() as u64,
            room - kept.data.len() as u64,
            scan,
        )?;
    }
    let left = len.saturating_sub(head + tail.len() as u64);
    data.extend_from_slice(gap_note(left, len).as_bytes());
    kept.append_to(&mut data);
    data.extend_from_slice(&tail);
    Ok((
        data,
        Cut::Middle {
            head,
            tail: tail.len() as u64,
        },
        kept.missed,
    ))
}

/// The lines of a part of a loader log that Send Logs leaves out which the known-problem checks match on.
#[derive(Default)]
struct Evidence {
    data: Vec<u8>,
    lines: usize,
    capped: bool,
    missed: Missed,
}

impl Evidence {
    fn is_empty(&self) -> bool {
        self.lines == 0 && !self.capped
    }

    /// Adds the matching lines of `from..to`, a part of the file that starts and ends at a line start, while
    /// they fit in `room` bytes more; reads the part line by line, never whole, as far as `limits` goes.
    fn scan(&mut self, path: &Path, from: u64, to: u64, room: u64, limits: Scan) -> std::io::Result<()> {
        if from >= to || self.capped {
            return Ok(());
        }
        let needles: Vec<&[u8]> = known_problems::log_needles()
            .iter()
            .map(|n| n.as_bytes())
            .collect();
        let mut f = std::fs::File::open(path)?;
        let start = from.max(to.saturating_sub(limits.bytes));
        f.seek(SeekFrom::Start(start))?;
        let mut reader = BufReader::with_capacity(SEARCH_CHUNK as usize, f.take(to - start));
        if start > from {
            self.missed.bytes += start - from + reader.skip_until(b'\n')? as u64;
        }
        let mut line = Vec::new();
        let mut used = 0_u64;
        loop {
            line.clear();
            if (&mut reader).take(limits.line).read_until(b'\n', &mut line)? == 0 {
                return Ok(());
            }
            if line.len() as u64 == limits.line
                && line.last() != Some(&b'\n')
                && reader.skip_until(b'\n')? > 1
            {
                self.missed.long_lines += 1;
            }
            if !needles.iter().any(|n| line.windows(n.len()).any(|w| w == *n)) {
                continue;
            }
            if line.last() != Some(&b'\n') {
                line.push(b'\n');
            }
            if used + line.len() as u64 > room {
                self.capped = true;
                return Ok(());
            }
            used += line.len() as u64;
            self.data.extend_from_slice(&line);
            self.lines += 1;
        }
    }

    fn append_to(&self, out: &mut Vec<u8>) {
        if self.is_empty() {
            return;
        }
        out.extend_from_slice(
            format!(
                "[swofty: {} line(s) from the part left out, kept for known problems]\n",
                self.lines
            )
            .as_bytes(),
        );
        out.extend_from_slice(&self.data);
        if self.capped {
            out.extend_from_slice(
                format!(
                    "[swofty: more such lines were left out: the {} limit for them was reached]\n",
                    size(EVIDENCE_KEEP)
                )
                .as_bytes(),
            );
        }
    }
}

fn gap_note(left: u64, len: u64) -> String {
    format!(
        "[swofty: left out {left} bytes ({}) of {} here]\n",
        size(left),
        size(len)
    )
}

/// The window stage's lines when its first line starts past `from` and before the tail that `rest` bytes
/// would keep: where they start and up to WINDOW_KEEP of them, at most half of `rest`, ending at a line end.
fn window_stage(
    path: &Path,
    from: u64,
    len: u64,
    rest: u64,
    search: u64,
) -> std::io::Result<Option<(u64, Vec<u8>)>> {
    let keep = WINDOW_KEEP.min(rest / 2);
    let end = len.saturating_sub(rest);
    if keep <= GAP_NOTE || end <= from {
        return Ok(None);
    }
    let Some(at) = find_line(path, from, end.min(from.saturating_add(search)), WINDOW_STAGE)? else {
        return Ok(None);
    };
    let mut f = std::fs::File::open(path)?;
    f.seek(SeekFrom::Start(at))?;
    let mut window = Vec::with_capacity(keep as usize);
    f.take(keep).read_to_end(&mut window)?;
    match window.iter().rposition(|&b| b == b'\n') {
        Some(nl) => window.truncate(nl + 1),
        None => return Ok(None),
    }
    Ok(Some((at, window)))
}

/// Where the first line holding `needle` in `from..end` starts, at or after `from`.
pub(super) fn find_line(path: &Path, from: u64, end: u64, needle: &[u8]) -> std::io::Result<Option<u64>> {
    let mut f = std::fs::File::open(path)?;
    let mut pos = from;
    let mut buf = Vec::new();
    while pos < end {
        let want = SEARCH_CHUNK.min(end - pos) + needle.len() as u64 - 1;
        f.seek(SeekFrom::Start(pos))?;
        buf.clear();
        (&mut f).take(want).read_to_end(&mut buf)?;
        if let Some(i) = buf.windows(needle.len()).position(|w| w == needle) {
            let hit = pos + i as u64;
            let back = hit.saturating_sub(from).min(4096);
            let mut before = vec![0; back as usize];
            f.seek(SeekFrom::Start(hit - back))?;
            f.read_exact(&mut before)?;
            let start = before
                .iter()
                .rposition(|&b| b == b'\n')
                .map_or(hit - back, |nl| hit - back + nl as u64 + 1);
            return Ok(Some(start));
        }
        if buf.len() < needle.len() {
            break;
        }
        pos += SEARCH_CHUNK;
    }
    Ok(None)
}

pub(super) fn read_head(path: &Path, cap: u64) -> std::io::Result<Vec<u8>> {
    let mut data = Vec::new();
    std::fs::File::open(path)?.take(cap).read_to_end(&mut data)?;
    Ok(data)
}

pub(super) fn read_ends(path: &Path, head: u64, tail: u64) -> std::io::Result<Vec<u8>> {
    let len = std::fs::metadata(path)?.len();
    if len <= head + tail {
        return read_head(path, head + tail);
    }
    let mut data = read_head(path, head)?;
    data.push(b'\n');
    data.extend(read_tail(path, tail)?.0);
    Ok(data)
}

pub(super) fn same_contents(a: &Path, b: &Path) -> bool {
    same_contents_by(a, b, COMPARE_BLOCK)
}

/// Compares the two files `block` bytes at a time, up to the first difference.
pub(super) fn same_contents_by(a: &Path, b: &Path, block: usize) -> bool {
    let compare = || -> std::io::Result<bool> {
        let (a, b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
        let len = a.metadata()?.len();
        Ok(b.metadata()?.len() == len && same_to_end(a, b, len, block)?)
    };
    compare().unwrap_or(false)
}

/// Whether `a` and `b` hold the same `len` bytes and both end there; a log its game still writes to can have
/// grown since `len` was read.
pub(super) fn same_to_end(
    mut a: impl Read,
    mut b: impl Read,
    len: u64,
    block: usize,
) -> std::io::Result<bool> {
    let (mut x, mut y) = (vec![0; block], vec![0; block]);
    let mut left = len;
    while left > 0 {
        let n = left.min(block as u64) as usize;
        a.read_exact(&mut x[..n])?;
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
        left -= n as u64;
    }
    Ok(a.read(&mut x[..1])? == 0 && b.read(&mut y[..1])? == 0)
}

pub(super) fn modified(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

pub(super) fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}
