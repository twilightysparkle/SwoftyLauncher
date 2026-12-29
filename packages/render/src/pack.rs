//! The `.swseq` frame pack, exactly as `native/src/core/hud/overlay/seq_pack.hpp` reads it: a 64-byte header,
//! `count` index entries of `{u64 offset, u32 size, u32 crc32}`, then the JPEG frames packed in order. All little
//! endian. The writer appends frames to `<pack>.part` as they arrive, so a render killed halfway resumes from the
//! first frame not yet written, and renames the part to the pack once it is complete.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const MAGIC: [u8; 8] = [0x53, 0x57, 0x53, 0x45, 0x51, 0x00, 0x00, 0x01];
pub const HEADER_SIZE: u64 = 64;
pub const INDEX_ENTRY: u64 = 16;
pub const MAX_FILE: u64 = 600 * 1024 * 1024;
pub const MAX_FRAME: usize = 2 * 1024 * 1024;
pub const MIN_FRAME: usize = 4;
pub const MAX_WALK: usize = 64 * 1024;
pub const MAX_COUNT: u32 = 1500;
pub const WIDTH: u32 = 1920;
pub const HEIGHT: u32 = 1080;
pub const FPS_NUM: u32 = 50;
pub const FPS_DEN: u32 = 1;
const SOF_LENGTH: usize = 17;

/// Why a frame is refused. The same checks the core makes before it decodes a frame, crc aside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    Size,
    Soi,
    SofMissing,
    Precision,
    Components,
    Dimensions,
    Eoi,
    Walk,
}

impl FrameError {
    pub fn text(self) -> &'static str {
        match self {
            FrameError::Size => "size not 4 B to 2 MiB",
            FrameError::Soi => "not a JPEG start",
            FrameError::SofMissing => "no baseline SOF0 before SOS",
            FrameError::Precision => "precision not 8",
            FrameError::Components => "components not 3",
            FrameError::Dimensions => "not 1920x1080",
            FrameError::Eoi => "missing FF D9 end",
            FrameError::Walk => "bad marker walk",
        }
    }
}

const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

/// CRC-32 (IEEE), as zlib and the core compute it.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in bytes {
        c = CRC_TABLE[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

fn be16(p: &[u8], at: usize) -> usize {
    (usize::from(p[at]) << 8) | usize::from(p[at + 1])
}

fn standalone(marker: u8) -> bool {
    marker == 0x01 || (0xD0..=0xD7).contains(&marker)
}

fn unsupported_sof(marker: u8) -> bool {
    matches!(
        marker,
        0xC1 | 0xC2 | 0xC3 | 0xC5 | 0xC6 | 0xC7 | 0xC9 | 0xCA | 0xCB | 0xCD | 0xCE | 0xCF
    )
}

fn locate_sof(p: &[u8]) -> Result<usize, FrameError> {
    let limit = p.len().min(MAX_WALK);
    let exhausted = if p.len() > MAX_WALK {
        FrameError::Walk
    } else {
        FrameError::SofMissing
    };
    let mut pos = 2;
    loop {
        if pos >= limit {
            return Err(exhausted);
        }
        if p[pos] != 0xFF {
            return Err(FrameError::Walk);
        }
        while pos < limit && p[pos] == 0xFF {
            pos += 1;
        }
        if pos >= limit {
            return Err(exhausted);
        }
        let marker = p[pos];
        pos += 1;
        if marker == 0x00 || marker == 0xD8 {
            return Err(FrameError::Walk);
        }
        if marker == 0xD9 || marker == 0xDA {
            return Err(FrameError::SofMissing);
        }
        if standalone(marker) {
            continue;
        }
        if pos + 2 > limit {
            return Err(FrameError::Walk);
        }
        let length = be16(p, pos);
        if length < 2 || length > limit - pos {
            return Err(FrameError::Walk);
        }
        if marker == 0xC0 {
            return Ok(pos);
        }
        if unsupported_sof(marker) {
            return Err(FrameError::SofMissing);
        }
        pos += length;
    }
}

fn check_sof(p: &[u8], at: usize) -> Result<(), FrameError> {
    if be16(p, at) != SOF_LENGTH {
        return Err(FrameError::Walk);
    }
    if p[at + 2] != 8 {
        return Err(FrameError::Precision);
    }
    if p[at + 7] != 3 {
        return Err(FrameError::Components);
    }
    if be16(p, at + 3) != HEIGHT as usize || be16(p, at + 5) != WIDTH as usize {
        return Err(FrameError::Dimensions);
    }
    Ok(())
}

/// The core's checks on one frame: 4 B to 2 MiB, SOI, a baseline SOF0 with 8-bit precision, 3 components and
/// 1920x1080 within the first 64 KiB, and FF D9 at the end.
pub fn check_frame(p: &[u8]) -> Result<(), FrameError> {
    if p.len() < MIN_FRAME || p.len() > MAX_FRAME {
        return Err(FrameError::Size);
    }
    if p[..3] != [0xFF, 0xD8, 0xFF] {
        return Err(FrameError::Soi);
    }
    check_sof(p, locate_sof(p)?)?;
    if p[p.len() - 2..] != [0xFF, 0xD9] {
        return Err(FrameError::Eoi);
    }
    Ok(())
}

/// The header of a pack of `count` frames whose file is `file_size` bytes long (0 while it is a part).
pub fn header(count: u32, file_size: u64) -> [u8; HEADER_SIZE as usize] {
    let mut h = [0u8; HEADER_SIZE as usize];
    h[..8].copy_from_slice(&MAGIC);
    let fields: [u32; 8] = [HEADER_SIZE as u32, WIDTH, HEIGHT, FPS_NUM, FPS_DEN, count, 0, 0];
    for (i, v) in fields.iter().enumerate() {
        h[8 + 4 * i..12 + 4 * i].copy_from_slice(&v.to_le_bytes());
    }
    h[40..48].copy_from_slice(&HEADER_SIZE.to_le_bytes());
    h[48..56].copy_from_slice(&data_offset(count).to_le_bytes());
    h[56..64].copy_from_slice(&file_size.to_le_bytes());
    h
}

fn data_offset(count: u32) -> u64 {
    HEADER_SIZE + INDEX_ENTRY * u64::from(count)
}

fn entry(offset: u64, size: u32, crc: u32) -> [u8; INDEX_ENTRY as usize] {
    let mut e = [0u8; INDEX_ENTRY as usize];
    e[..8].copy_from_slice(&offset.to_le_bytes());
    e[8..12].copy_from_slice(&size.to_le_bytes());
    e[12..16].copy_from_slice(&crc.to_le_bytes());
    e
}

/// The frame count in a pack's header, when it reads as one.
pub fn count(path: &Path) -> Option<u32> {
    let mut h = [0u8; HEADER_SIZE as usize];
    File::open(path).ok()?.read_exact(&mut h).ok()?;
    (h[..8] == MAGIC).then(|| u32::from_le_bytes([h[28], h[29], h[30], h[31]]))
}

/// `<pack>.part`.
pub fn part_path(pack: &Path) -> PathBuf {
    let mut name = pack.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    pack.with_file_name(name)
}

#[derive(Debug)]
pub enum AppendError {
    Frame(FrameError),
    /// The pack would pass 600 MiB.
    TooBig,
    /// Every frame is written already.
    Full,
    Io(io::Error),
}

impl std::fmt::Display for AppendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AppendError::Frame(e) => f.write_str(e.text()),
            AppendError::TooBig => f.write_str("the pack would pass 600 MiB"),
            AppendError::Full => f.write_str("more frames than the page said"),
            AppendError::Io(e) => write!(f, "can't write the pack: {e}"),
        }
    }
}

/// Writes one pack, frame by frame, to its part file.
#[derive(Debug)]
pub struct Writer {
    file: File,
    part: PathBuf,
    pack: PathBuf,
    frames: u32,
    written: u32,
    end: u64,
    limit: u64,
}

/// The final header, and the file cut at the end of its last frame.
fn seal(file: &mut File, frames: u32, end: u64) -> io::Result<()> {
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&header(frames, end))?;
    file.set_len(end)?;
    file.sync_all()
}

impl Writer {
    /// A new part for `frames` frames (1..=1500), replacing any part already there.
    pub fn create(pack: &Path, frames: u32) -> io::Result<Self> {
        if !(1..=MAX_COUNT).contains(&frames) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "frame count out of range",
            ));
        }
        if let Some(dir) = pack.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let part = part_path(pack);
        let mut file = crate::file::create_fresh(&part, true)?;
        file.write_all(&header(frames, 0))?;
        file.write_all(&vec![0u8; (INDEX_ENTRY * u64::from(frames)) as usize])?;
        Ok(Self {
            file,
            part,
            pack: pack.to_path_buf(),
            frames,
            written: 0,
            end: data_offset(frames),
            limit: MAX_FILE,
        })
    }

    /// The part of `pack` left by an earlier render, holding every frame up to the first that is missing, torn
    /// or fails its checks; what follows is cut off. `None` when there is no part, or it is not one (it is
    /// deleted then).
    pub fn resume(pack: &Path) -> io::Result<Option<Self>> {
        let part = part_path(pack);
        if crate::file::is_link(&part) {
            crate::file::remove_stale(&part)?;
            return Ok(None);
        }
        let mut file = match crate::file::no_follow(OpenOptions::new().read(true).write(true)).open(&part) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let len = file.metadata()?.len();
        let mut h = [0u8; HEADER_SIZE as usize];
        let read = file.read_exact(&mut h);
        let frames = u32::from_le_bytes([h[28], h[29], h[30], h[31]]);
        let fits = read.is_ok()
            && h[..56] == header(frames.max(1), 0)[..56]
            && (1..=MAX_COUNT).contains(&frames)
            && len >= data_offset(frames);
        if !fits {
            drop(file);
            std::fs::remove_file(part)?;
            return Ok(None);
        }
        let mut index = vec![0u8; (INDEX_ENTRY * u64::from(frames)) as usize];
        file.read_exact(&mut index)?;
        let mut end = data_offset(frames);
        let mut written = 0u32;
        let mut frame = Vec::new();
        for e in index.chunks_exact(INDEX_ENTRY as usize) {
            let offset = u64::from_le_bytes(e[..8].try_into().unwrap_or_default());
            let size = u32::from_le_bytes(e[8..12].try_into().unwrap_or_default());
            let crc = u32::from_le_bytes(e[12..16].try_into().unwrap_or_default());
            let size_ok = (MIN_FRAME..=MAX_FRAME).contains(&(size as usize));
            if !size_ok || offset != end || end + u64::from(size) > len || end + u64::from(size) > MAX_FILE {
                break;
            }
            frame.resize(size as usize, 0);
            file.seek(SeekFrom::Start(offset))?;
            file.read_exact(&mut frame)?;
            if crc32(&frame) != crc || check_frame(&frame).is_err() {
                break;
            }
            end += u64::from(size);
            written += 1;
        }
        let unused = (INDEX_ENTRY * u64::from(frames - written)) as usize;
        file.seek(SeekFrom::Start(HEADER_SIZE + INDEX_ENTRY * u64::from(written)))?;
        file.write_all(&vec![0u8; unused])?;
        file.set_len(end)?;
        Ok(Some(Self {
            file,
            part,
            pack: pack.to_path_buf(),
            frames,
            written,
            end,
            limit: MAX_FILE,
        }))
    }

    pub fn frames(&self) -> u32 {
        self.frames
    }

    pub fn written(&self) -> u32 {
        self.written
    }

    pub fn bytes(&self) -> u64 {
        self.end
    }

    /// Checks `frame` and writes it as the next frame: its bytes, then its index entry.
    pub fn append(&mut self, frame: &[u8]) -> Result<(), AppendError> {
        check_frame(frame).map_err(AppendError::Frame)?;
        if self.written >= self.frames {
            return Err(AppendError::Full);
        }
        let end = self.end + frame.len() as u64;
        if end > self.limit {
            return Err(AppendError::TooBig);
        }
        let at = HEADER_SIZE + INDEX_ENTRY * u64::from(self.written);
        let index = entry(self.end, frame.len() as u32, crc32(frame));
        self.file
            .seek(SeekFrom::Start(self.end))
            .and_then(|_| self.file.write_all(frame))
            .and_then(|()| self.file.seek(SeekFrom::Start(at)))
            .and_then(|_| self.file.write_all(&index))
            .map_err(AppendError::Io)?;
        self.end = end;
        self.written += 1;
        Ok(())
    }

    /// Writes the final header and renames the part to the pack. Every frame must be written. If any step fails,
    /// the part is deleted.
    pub fn finish(self) -> io::Result<PathBuf> {
        let Self {
            mut file,
            part,
            pack,
            frames,
            written,
            end,
            ..
        } = self;
        let sealed = if written == frames {
            seal(&mut file, frames, end)
        } else {
            Err(io::Error::new(io::ErrorKind::InvalidData, "frames are missing"))
        };
        drop(file);
        match sealed.and_then(|()| std::fs::rename(&part, &pack)) {
            Ok(()) => Ok(pack),
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                Err(e)
            }
        }
    }

    /// Deletes the part.
    pub fn discard(self) {
        drop(self.file);
        let _ = std::fs::remove_file(&self.part);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{TempDir, frame, jpeg};

    /// `pack.py write` of `testing::frame(0..5)`, the reference writer the core's checker was built against.
    const GOLDEN: &[u8] = include_bytes!("../tests/fixtures/five-frames.swseq");

    #[test]
    fn crc32_matches_zlib() {
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(&frame(0)), 0x764B_42CB);
    }

    #[test]
    fn a_pack_is_byte_identical_to_pack_py() {
        let dir = TempDir::new("pack-golden");
        let pack = dir.path().join("x").join("job.swseq");
        let mut w = Writer::create(&pack, 5).unwrap();
        for i in 0..5 {
            w.append(&frame(i)).unwrap();
        }
        assert!(part_path(&pack).is_file());
        assert!(!pack.exists());
        let done = w.finish().unwrap();
        assert_eq!(done, pack);
        assert!(!part_path(&pack).exists());
        assert_eq!(std::fs::read(&pack).unwrap(), GOLDEN);
        assert_eq!(count(&pack), Some(5));
    }

    #[test]
    fn a_resumed_pack_is_the_same_as_one_written_at_once() {
        let dir = TempDir::new("pack-resume");
        let pack = dir.path().join("job.swseq");
        let mut w = Writer::create(&pack, 5).unwrap();
        w.append(&frame(0)).unwrap();
        w.append(&frame(1)).unwrap();
        drop(w);
        let mut w = Writer::resume(&pack).unwrap().unwrap();
        assert_eq!((w.frames(), w.written()), (5, 2));
        w.append(&frame(2)).unwrap();
        drop(w);
        let mut w = Writer::resume(&pack).unwrap().unwrap();
        assert_eq!(w.written(), 3);
        w.append(&frame(3)).unwrap();
        w.append(&frame(4)).unwrap();
        w.finish().unwrap();
        assert_eq!(std::fs::read(pack).unwrap(), GOLDEN);
    }

    #[test]
    fn a_torn_or_corrupt_tail_is_cut_off_on_resume() {
        let dir = TempDir::new("pack-torn");
        let pack = dir.path().join("job.swseq");
        let mut w = Writer::create(&pack, 5).unwrap();
        for i in 0..3 {
            w.append(&frame(i)).unwrap();
        }
        let end_after_two = data_offset(5) + (frame(0).len() + frame(1).len()) as u64;
        drop(w);
        // The third frame's last byte is lost: its crc fails, so only two frames are kept.
        let part = part_path(&pack);
        let len = std::fs::metadata(&part).unwrap().len();
        OpenOptions::new()
            .write(true)
            .open(&part)
            .unwrap()
            .set_len(len - 1)
            .unwrap();
        let mut w = Writer::resume(&pack).unwrap().unwrap();
        assert_eq!(w.written(), 2);
        assert_eq!(w.bytes(), end_after_two);
        assert_eq!(std::fs::metadata(&part).unwrap().len(), end_after_two);
        for i in 2..5 {
            w.append(&frame(i)).unwrap();
        }
        w.finish().unwrap();
        assert_eq!(std::fs::read(&pack).unwrap(), GOLDEN);

        // Data written past the last index entry (a frame whose entry never landed) is dropped.
        let mut w = Writer::create(&pack, 5).unwrap();
        w.append(&frame(0)).unwrap();
        drop(w);
        let mut f = OpenOptions::new().append(true).open(part).unwrap();
        f.write_all(&frame(1)).unwrap();
        drop(f);
        let w = Writer::resume(&pack).unwrap().unwrap();
        assert_eq!(w.written(), 1);
        assert_eq!(w.bytes(), data_offset(5) + frame(0).len() as u64);
    }

    #[test]
    fn a_pack_that_cannot_be_finished_leaves_no_part() {
        let dir = TempDir::new("pack-unfinished");
        let pack = dir.path().join("job.swseq");
        let mut w = Writer::create(&pack, 2).unwrap();
        w.append(&frame(0)).unwrap();
        w.append(&frame(1)).unwrap();
        // A folder where the pack goes: the rename fails.
        std::fs::create_dir_all(pack.join("in-the-way")).unwrap();
        assert!(w.finish().is_err());
        assert!(!part_path(&pack).exists());

        let other = dir.path().join("short.swseq");
        let mut w = Writer::create(&other, 2).unwrap();
        w.append(&frame(0)).unwrap();
        assert!(w.finish().is_err());
        assert!(!part_path(&other).exists());
        assert!(!other.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_at_the_part_is_never_written_through() {
        let dir = TempDir::new("pack-link");
        let outside = dir.path().join("outside.bin");
        std::fs::write(&outside, "keep").unwrap();
        let pack = dir.path().join("job.swseq");
        std::os::unix::fs::symlink(&outside, part_path(&pack)).unwrap();
        assert!(Writer::resume(&pack).unwrap().is_none());
        assert!(!part_path(&pack).exists());
        std::os::unix::fs::symlink(&outside, part_path(&pack)).unwrap();
        let mut w = Writer::create(&pack, 1).unwrap();
        w.append(&frame(0)).unwrap();
        w.finish().unwrap();
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "keep");
        assert_eq!(count(&pack), Some(1));
    }

    #[test]
    fn a_part_that_is_not_a_pack_is_deleted() {
        let dir = TempDir::new("pack-junk");
        let pack = dir.path().join("job.swseq");
        assert!(Writer::resume(&pack).unwrap().is_none());
        std::fs::write(part_path(&pack), b"not a pack at all").unwrap();
        assert!(Writer::resume(&pack).unwrap().is_none());
        assert!(!part_path(&pack).exists());
        let mut wrong = header(5, 0).to_vec();
        wrong[12] = 0;
        wrong.resize(1000, 0);
        std::fs::write(part_path(&pack), &wrong).unwrap();
        assert!(Writer::resume(&pack).unwrap().is_none());
    }

    #[test]
    fn a_pack_finishes_only_with_every_frame_and_takes_no_more() {
        let dir = TempDir::new("pack-count");
        let pack = dir.path().join("job.swseq");
        assert!(Writer::create(&pack, 0).is_err());
        assert!(Writer::create(&pack, 1501).is_err());
        let mut w = Writer::create(&pack, 2).unwrap();
        w.append(&frame(0)).unwrap();
        assert!(w.finish().is_err());
        assert!(!pack.exists());
        let mut w = Writer::create(&pack, 1).unwrap();
        w.append(&frame(0)).unwrap();
        assert!(matches!(w.append(&frame(1)), Err(AppendError::Full)));
        w.limit = w.bytes();
        assert!(w.finish().is_ok());
        let mut w = Writer::create(&pack, 2).unwrap();
        w.limit = w.bytes() + frame(0).len() as u64;
        w.append(&frame(0)).unwrap();
        assert!(matches!(w.append(&frame(1)), Err(AppendError::TooBig)));
        w.discard();
        assert!(!part_path(&pack).exists());
    }

    #[test]
    fn frames_get_the_cores_checks() {
        assert_eq!(check_frame(&frame(3)), Ok(()));
        assert_eq!(check_frame(&jpeg(0, 1280, 720)), Err(FrameError::Dimensions));
        assert_eq!(check_frame(&jpeg(0, 1080, 1920)), Err(FrameError::Dimensions));
        // SOI (2 bytes), APP0 (marker 2, segment 16), SOF0 marker (2): its length field starts at 22.
        let at_sof = 22;
        let mut progressive = frame(0);
        progressive[at_sof - 1] = 0xC2;
        assert_eq!(check_frame(&progressive), Err(FrameError::SofMissing));
        let mut twelve_bit = frame(0);
        twelve_bit[at_sof + 2] = 12;
        assert_eq!(check_frame(&twelve_bit), Err(FrameError::Precision));
        let mut grey = frame(0);
        grey[at_sof + 7] = 1;
        assert_eq!(check_frame(&grey), Err(FrameError::Components));
        let mut open_end = frame(0);
        open_end.pop();
        assert_eq!(check_frame(&open_end), Err(FrameError::Eoi));
        let mut png = frame(0);
        png[0] = 0x89;
        assert_eq!(check_frame(&png), Err(FrameError::Soi));
        assert_eq!(check_frame(&[0xFF, 0xD8, 0xFF]), Err(FrameError::Size));
        let mut big = frame(0);
        big.resize(MAX_FRAME + 1, 0);
        assert_eq!(check_frame(&big), Err(FrameError::Size));
        assert_eq!(
            check_frame(&[0xFF, 0xD8, 0xFF, 0xD9]),
            Err(FrameError::SofMissing)
        );
        assert_eq!(
            check_frame(&[0xFF, 0xD8, 0xFF, 0x00, 0xFF, 0xD9]),
            Err(FrameError::Walk)
        );
        let mut no_sof = vec![0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x02];
        no_sof.extend_from_slice(&[0xFF, 0xD9]);
        assert_eq!(check_frame(&no_sof), Err(FrameError::SofMissing));
        let mut long_segment = frame(0);
        long_segment[4] = 0xFF;
        assert_eq!(check_frame(&long_segment), Err(FrameError::Walk));
    }

    #[test]
    fn a_refused_frame_is_not_written() {
        let dir = TempDir::new("pack-refused");
        let pack = dir.path().join("job.swseq");
        let mut w = Writer::create(&pack, 2).unwrap();
        let before = w.bytes();
        assert!(matches!(
            w.append(&jpeg(0, 640, 480)),
            Err(AppendError::Frame(FrameError::Dimensions))
        ));
        assert_eq!((w.written(), w.bytes()), (0, before));
    }
}
