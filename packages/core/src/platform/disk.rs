//! The volumes an install writes to: which one a folder is on, and how much
//! room it has left.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    /// Tells two volumes apart.
    pub id: String,
    /// The name players know it by: `C:` on Windows, its mount point elsewhere.
    pub name: String,
}

/// The volume `path` is on, measured at its nearest existing folder.
pub fn volume(path: &Path) -> Option<Volume> {
    sys::volume(existing(path)?)
}

/// The bytes this process may still write on the volume `path` is on.
pub fn free_space(path: &Path) -> Option<u64> {
    Some(space(path)?.free)
}

/// The bytes a volume has in all and those this process may still write on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Space {
    pub size: u64,
    pub free: u64,
}

/// The space on the volume `path` is on.
pub fn space(path: &Path) -> Option<Space> {
    sys::space(existing(path)?)
}

/// Whether the drive `path` is really on says reading from many places at once costs it time, as a hard disk does.
/// None where it doesn't say.
pub fn seeks(path: &Path) -> Option<bool> {
    let real = crate::data::relocate::real_path(path);
    existing(&real)
        .and_then(sys::drive)
        .and_then(sys::seekless)
        .map(|seekless| !seekless)
}

/// Whether `e` says the volume, or this account's quota on it, is full.
pub fn is_full(e: &std::io::Error) -> bool {
    const ERROR_HANDLE_DISK_FULL: i32 = 39;
    const ERROR_DISK_FULL: i32 = 112;
    use std::io::ErrorKind::{QuotaExceeded, StorageFull};
    matches!(e.kind(), StorageFull | QuotaExceeded)
        || (cfg!(windows) && matches!(e.raw_os_error(), Some(ERROR_HANDLE_DISK_FULL | ERROR_DISK_FULL)))
}

/// Whether `e` says the volume itself is full: [`is_full`] but for a quota, which leaves the volume its free space.
pub fn is_out_of_room(e: &std::io::Error) -> bool {
    is_full(e) && e.kind() != std::io::ErrorKind::QuotaExceeded
}

/// Whether every one of `folders` is on a drive that says reading from many places at once costs it nothing, as an SSD
/// does and a hard disk doesn't. A drive that doesn't say counts as one that seeks. A folder not made yet counts as
/// the one it will be in.
pub(crate) fn all_seekless<'a>(folders: impl IntoIterator<Item = &'a Path>) -> bool {
    let mut asked = std::collections::BTreeSet::new();
    let folders = match cfg!(windows) {
        true => turns(folders),
        false => folders.into_iter().collect(),
    };
    all_real(folders, |folder| {
        existing(folder)
            .and_then(sys::drive)
            .is_some_and(|drive| !asked.insert(drive) || sys::seekless(drive) == Some(true))
    })
}

/// The paths that say which drives `folders` are on, on Windows, where only a link leads from one drive to another: for
/// each folder the nearest link on its path, or else the drive's own folder. A build has thousands of folders, and
/// finding out where one really is takes far longer than whether it is a link.
fn turns<'a>(folders: impl IntoIterator<Item = &'a Path>) -> Vec<&'a Path> {
    let mut looked = std::collections::HashSet::new();
    let mut turns = Vec::new();
    for folder in folders {
        if !folder.is_absolute() || folder.components().any(|c| c == std::path::Component::ParentDir) {
            turns.push(folder);
            continue;
        }
        for at in folder.ancestors().take_while(|at| looked.insert(*at)) {
            if at.parent().is_none() || at.is_symlink() {
                turns.push(at);
                break;
            }
        }
    }
    turns
}

/// Whether the drive `path` is really on says it seeks, as a hard disk does. False where it doesn't say.
pub fn hard_disk(path: &Path) -> bool {
    seeks(path) == Some(true)
}

/// Whether `says` holds for where each of `folders` really is: a junction can lead to another drive than its path
/// starts with.
fn all_real<'a>(folders: impl IntoIterator<Item = &'a Path>, mut says: impl FnMut(&Path) -> bool) -> bool {
    let folders: std::collections::BTreeSet<&Path> = folders.into_iter().collect();
    folders
        .into_iter()
        .all(|folder| says(&crate::data::relocate::real_path(folder)))
}

/// How many names the file at `path` has: with more than one, deleting `path` frees nothing. None when it can't be told.
pub(crate) fn links(path: &Path) -> Option<u64> {
    sys::links(path)
}

/// The volume and number of the file at `path`, the same for each of its hard links. None when it can't be told.
pub(crate) fn file_id(path: &Path) -> Option<(u64, u128)> {
    sys::file_id(path).filter(|(_, id)| *id != 0 && *id != u128::MAX)
}

/// `bytes` in the binary gigabytes Windows shows, to one decimal.
pub fn gb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / (1u64 << 30) as f64)
}

/// `path` without spaces where Windows keeps a short (8.3) name for the folders that have them, for a program
/// that splits its arguments at spaces; a file that isn't there yet keeps its own name in its folder's short path.
/// `path` as it is elsewhere, without spaces, or when the volume keeps no short names.
pub fn spaceless(path: &Path) -> PathBuf {
    if !path.to_string_lossy().contains(' ') {
        return path.to_path_buf();
    }
    if path.exists() {
        return sys::short(path).unwrap_or_else(|| path.to_path_buf());
    }
    match (path.parent(), path.file_name()) {
        (Some(dir), Some(name)) if dir.exists() => sys::short(dir)
            .map(|d| d.join(name))
            .unwrap_or_else(|| path.to_path_buf()),
        _ => path.to_path_buf(),
    }
}

fn existing(path: &Path) -> Option<&Path> {
    path.ancestors().find(|a| !a.as_os_str().is_empty() && a.exists())
}

#[cfg(windows)]
mod sys {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use super::{Space, Volume};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, available: *mut u64, total: *mut u64, free: *mut u64) -> i32;
        fn GetVolumePathNameW(path: *const u16, out: *mut u16, len: u32) -> i32;
        fn GetShortPathNameW(long: *const u16, short: *mut u16, len: u32) -> u32;
        fn DeviceIoControl(
            device: *mut std::ffi::c_void,
            code: u32,
            input: *const std::ffi::c_void,
            input_len: u32,
            output: *mut std::ffi::c_void,
            output_len: u32,
            returned: *mut u32,
            overlapped: *mut std::ffi::c_void,
        ) -> i32;
        fn GetFileInformationByHandleEx(
            file: *mut std::ffi::c_void,
            class: i32,
            info: *mut std::ffi::c_void,
            size: u32,
        ) -> i32;
    }

    /// What Windows tells about the file at `path` as `T`, the structure of `class`.
    ///
    /// # Safety
    /// `T` must be the `repr(C)` structure `class` stands for, valid for any bytes.
    unsafe fn info<T: Default>(path: &Path, class: i32) -> Option<T> {
        use std::os::windows::io::AsRawHandle;
        let file = std::fs::File::open(path).ok()?;
        let mut info = T::default();
        // SAFETY: the handle is open for the call, and the caller says `info` is `class`'s structure, of the size passed.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                class,
                (&raw mut info).cast(),
                std::mem::size_of::<T>() as u32,
            )
        } != 0;
        ok.then_some(info)
    }

    pub fn file_id(path: &Path) -> Option<(u64, u128)> {
        const FILE_ID_INFO: i32 = 18;
        #[repr(C)]
        #[derive(Default)]
        struct IdInfo {
            volume: u64,
            id: [u8; 16],
        }
        // SAFETY: `IdInfo` is FILE_ID_INFO.
        let info: IdInfo = unsafe { info(path, FILE_ID_INFO) }?;
        Some((info.volume, u128::from_le_bytes(info.id)))
    }

    pub fn links(path: &Path) -> Option<u64> {
        const FILE_STANDARD_INFO: i32 = 1;
        #[repr(C)]
        #[derive(Default)]
        struct StandardInfo {
            allocated: i64,
            len: i64,
            links: u32,
            deleting: u8,
            folder: u8,
        }
        // SAFETY: `StandardInfo` is FILE_STANDARD_INFO.
        let info: StandardInfo = unsafe { info(path, FILE_STANDARD_INFO) }?;
        Some(info.links.into())
    }

    pub fn short(path: &Path) -> Option<std::path::PathBuf> {
        use std::os::windows::ffi::OsStringExt;
        let long = wide(path);
        let mut out = vec![0u16; 1024];
        // SAFETY: both buffers outlive the call, and `out`'s length is passed; a result longer than `out` is
        // refused below.
        let len = unsafe { GetShortPathNameW(long.as_ptr(), out.as_mut_ptr(), out.len() as u32) } as usize;
        (len > 0 && len < out.len()).then(|| std::ffi::OsString::from_wide(&out[..len]).into())
    }

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
    }

    pub fn space(path: &Path) -> Option<Space> {
        let path = wide(path);
        let mut space = Space { size: 0, free: 0 };
        // SAFETY: the path is NUL-terminated and outlives the call; the
        // output left null is optional.
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                path.as_ptr(),
                &mut space.free,
                &mut space.size,
                std::ptr::null_mut(),
            )
        } != 0;
        ok.then_some(space)
    }

    /// The drive letter `path` starts with.
    pub fn drive(path: &Path) -> Option<u8> {
        use std::path::{Component, Prefix};
        match path.components().next()? {
            Component::Prefix(p) => match p.kind() {
                Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => Some(letter.to_ascii_uppercase()),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether the drive `letter` says it has no seek penalty; None when it doesn't say.
    pub fn seekless(letter: u8) -> Option<bool> {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;
        const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x2D_1400;
        const SEEK_PENALTY: u32 = 7;
        const SHARE_READ_WRITE: u32 = 3;
        #[repr(C)]
        struct Query {
            property: u32,
            kind: u32,
            more: [u8; 4],
        }
        #[repr(C)]
        #[derive(Default)]
        struct Descriptor {
            version: u32,
            size: u32,
            seeks: u8,
        }
        // Asking for no access to the volume needs no admin rights.
        let volume = std::fs::OpenOptions::new()
            .access_mode(0)
            .share_mode(SHARE_READ_WRITE)
            .open(format!(r"\\.\{}:", letter as char))
            .ok()?;
        let query = Query {
            property: SEEK_PENALTY,
            kind: 0,
            more: [0; 4],
        };
        let (mut out, mut len) = (Descriptor::default(), 0);
        let size = std::mem::size_of::<Descriptor>() as u32;
        // SAFETY: the handle is open for the call, and both buffers outlive it with the sizes passed.
        let ok = unsafe {
            DeviceIoControl(
                volume.as_raw_handle(),
                IOCTL_STORAGE_QUERY_PROPERTY,
                (&raw const query).cast(),
                std::mem::size_of::<Query>() as u32,
                (&raw mut out).cast(),
                size,
                &mut len,
                std::ptr::null_mut(),
            )
        } != 0;
        (ok && len >= size).then_some(out.seeks == 0)
    }

    pub fn volume(path: &Path) -> Option<Volume> {
        let path = wide(path);
        let mut out = vec![0u16; 1024];
        // SAFETY: both buffers outlive the call, and `out`'s length is passed.
        if unsafe { GetVolumePathNameW(path.as_ptr(), out.as_mut_ptr(), out.len() as u32) } == 0 {
            return None;
        }
        let end = out.iter().position(|&c| c == 0).unwrap_or(out.len());
        let root = String::from_utf16_lossy(&out[..end]);
        Some(Volume {
            id: root.to_lowercase(),
            name: root.trim_end_matches('\\').to_owned(),
        })
    }
}

#[cfg(target_os = "linux")]
mod sys {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    use super::{Space, Volume};

    pub fn short(_: &Path) -> Option<std::path::PathBuf> {
        None
    }

    pub fn space(path: &Path) -> Option<Space> {
        let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
        // SAFETY: statvfs fills the zeroed struct, and the path is
        // NUL-terminated and outlives the call.
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        (unsafe { libc::statvfs(path.as_ptr(), &mut s) } == 0).then(|| Space {
            size: s.f_blocks.saturating_mul(s.f_frsize),
            free: s.f_bavail.saturating_mul(s.f_frsize),
        })
    }

    pub fn links(path: &Path) -> Option<u64> {
        std::fs::metadata(path).ok().map(|m| m.nlink())
    }

    pub fn file_id(path: &Path) -> Option<(u64, u128)> {
        std::fs::metadata(path).ok().map(|m| (m.dev(), m.ino().into()))
    }

    /// The device `path` is on.
    pub fn drive(path: &Path) -> Option<u64> {
        std::fs::metadata(path).ok().map(|m| m.dev())
    }

    /// Whether the block device `dev` says it doesn't rotate; None when it doesn't say, as for a btrfs volume. A
    /// partition's queue is its disk's.
    pub fn seekless(dev: u64) -> Option<bool> {
        let at = format!("/sys/dev/block/{}:{}", libc::major(dev), libc::minor(dev));
        let read = |queue: &str| std::fs::read_to_string(format!("{at}/{queue}/rotational")).ok();
        let says = read("queue").or_else(|| read("../queue"))?;
        Some(says.trim() == "0")
    }

    pub fn volume(path: &Path) -> Option<Volume> {
        let dev = std::fs::metadata(path).ok()?.dev();
        let mount = path
            .ancestors()
            .take_while(|a| std::fs::metadata(a).is_ok_and(|m| m.dev() == dev))
            .last()?;
        Some(Volume {
            id: dev.to_string(),
            name: mount.display().to_string(),
        })
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod sys {
    use std::path::Path;

    use super::{Space, Volume};

    pub fn short(_: &Path) -> Option<std::path::PathBuf> {
        None
    }

    pub fn space(_: &Path) -> Option<Space> {
        None
    }

    pub fn links(_: &Path) -> Option<u64> {
        None
    }

    pub fn file_id(_: &Path) -> Option<(u64, u128)> {
        None
    }

    pub fn drive(_: &Path) -> Option<u8> {
        None
    }

    pub fn seekless(_: u8) -> Option<bool> {
        None
    }

    pub fn volume(_: &Path) -> Option<Volume> {
        None
    }
}

/// The folders an install writes to, each with the volume it is on.
pub(crate) fn volumes<'a>(dirs: impl IntoIterator<Item = (&'a Path, u64)>) -> Vec<(PathBuf, Volume, u64)> {
    let mut out: Vec<(PathBuf, Volume, u64)> = Vec::new();
    for (dir, bytes) in dirs {
        let Some(v) = volume(dir) else { continue };
        match out.iter_mut().find(|(_, o, _)| o.id == v.id) {
            Some((_, _, total)) => *total += bytes,
            None => out.push((dir.to_path_buf(), v, bytes)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_a_full_disk_from_other_errors() {
        assert!(is_full(&std::io::Error::from(std::io::ErrorKind::StorageFull)));
        assert!(is_full(&std::io::Error::from(std::io::ErrorKind::QuotaExceeded)));
        assert!(is_out_of_room(&std::io::Error::from(
            std::io::ErrorKind::StorageFull
        )));
        assert!(!is_out_of_room(&std::io::Error::from(
            std::io::ErrorKind::QuotaExceeded
        )));
        assert!(!is_full(&std::io::Error::from(
            std::io::ErrorKind::PermissionDenied
        )));
        #[cfg(unix)]
        assert!(is_full(&std::io::Error::from_raw_os_error(28)));
        #[cfg(windows)]
        assert!(
            is_full(&std::io::Error::from_raw_os_error(112))
                && is_full(&std::io::Error::from_raw_os_error(39))
        );
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn measures_the_volume_of_a_folder_not_made_yet() {
        let dir = std::env::temp_dir();
        let v = volume(&dir).unwrap();
        assert_eq!(volume(&dir.join("not/made/yet")), Some(v.clone()));
        let there = space(&dir.join("not/made/yet")).unwrap();
        assert!(there.size > 0 && there.free <= there.size);
        let both = volumes([(dir.as_path(), 5), (dir.join("x").as_path(), 7)]);
        assert_eq!(both.len(), 1);
        assert_eq!((&both[0].1, both[0].2), (&v, 12));
    }

    #[test]
    fn hard_links_are_one_file_and_a_copy_is_another() {
        let dir = std::env::temp_dir().join(format!("swofty-file-id-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let [a, linked, copied] = ["a", "linked", "copied"].map(|n| dir.join(n));
        std::fs::write(&a, b"one").unwrap();
        std::fs::hard_link(&a, &linked).unwrap();
        std::fs::copy(&a, &copied).unwrap();
        let id = file_id(&a);
        assert!(id.is_some());
        assert_eq!(file_id(&linked), id);
        assert_ne!(file_id(&copied), id);
        assert_eq!((links(&a), links(&copied)), (Some(2), Some(1)));
        assert_eq!(file_id(&dir.join("missing")), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_path_on_no_known_drive_counts_as_one_that_seeks() {
        let temp = std::env::temp_dir();
        assert!(all_seekless([]));
        assert_eq!(seeks(Path::new("")), None);
        assert!(!hard_disk(Path::new("")));
        assert!(!all_seekless([Path::new("")]));
        assert!(!all_seekless([temp.as_path(), Path::new("")]));
        assert_eq!(
            all_seekless([temp.as_path(), temp.as_path()]),
            all_seekless([temp.as_path()])
        );
        assert_eq!(
            all_seekless([temp.join("not/made/yet").as_path()]),
            all_seekless([temp.as_path()])
        );
    }

    #[cfg(any(windows, unix))]
    #[test]
    fn a_folder_behind_a_link_is_asked_about_where_it_really_is() {
        use crate::data::relocate::{link, real_path};
        let root = std::env::temp_dir().join(format!("swofty-real-drive-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let (disk, data) = (root.join("disk"), root.join("data"));
        std::fs::create_dir_all(disk.join("addons")).unwrap();
        link::create(&disk, &data).unwrap();
        let mut asked = Vec::new();
        let folders = [data.join("addons"), data.join("cache/maps"), data.join("addons")];
        assert!(all_real(folders.iter().map(PathBuf::as_path), |at| {
            asked.push(at.to_path_buf());
            true
        }));
        let disk = real_path(&disk);
        assert_eq!(asked, [disk.join("addons"), disk.join("cache/maps")]);
        assert!(!all_real([data.as_path(), root.as_path()], |at| at != disk));
        link::remove(&data).unwrap();
        std::fs::remove_dir_all(&root).ok();
    }

    #[cfg(windows)]
    #[test]
    fn of_many_folders_only_the_links_and_the_drive_are_looked_up() {
        use crate::data::relocate::link;
        let root = std::env::temp_dir().join(format!("swofty-drive-turns-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let (disk, data) = (root.join("disk"), root.join("data"));
        std::fs::create_dir_all(disk.join("maps/ring/ai")).unwrap();
        link::create(&disk, &data).unwrap();
        let behind = [
            data.join("maps/ring/ai"),
            data.join("maps/ring"),
            data.join("not/made/yet"),
            data.clone(),
        ];
        let paths = |of: &[PathBuf]| -> Vec<PathBuf> {
            let turns = turns(of.iter().map(PathBuf::as_path));
            turns.into_iter().map(Path::to_path_buf).collect()
        };
        assert_eq!(paths(&behind), std::slice::from_ref(&data));
        let top = root.ancestors().last().unwrap().to_path_buf();
        let plain = [disk.join("maps/ring"), disk.join("maps/ring/ai"), root.clone()];
        assert_eq!(paths(&plain), std::slice::from_ref(&top));
        assert_eq!(paths(&[data.join("maps"), disk.clone()]), [data.clone(), top]);
        let odd = [PathBuf::new(), PathBuf::from("maps"), data.join("../maps")];
        assert_eq!(paths(&odd), odd);
        link::remove(&data).unwrap();
        std::fs::remove_dir_all(&root).ok();
    }

    /// A link on one volume to a folder on another, as a data folder moved off the Windows drive leaves: on Windows
    /// the link is in the local app data folder and the folder it leads to with the temp files, which CI has on
    /// another drive; on Linux they are in the temp folder and in `/dev/shm`.
    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn a_folder_behind_a_link_is_on_the_volume_the_link_leads_to() {
        use crate::data::relocate::link;
        let name = format!("swofty-linked-volume-{}", std::process::id());
        let (at, to) = if cfg!(windows) {
            let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
            (local, std::env::temp_dir())
        } else {
            (std::env::temp_dir(), PathBuf::from("/dev/shm"))
        };
        let (root, elsewhere) = (at.join(&name), to.join(format!("{name}-moved")));
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(elsewhere.join("cache/overlay")).unwrap();
        let data = root.join("data");
        link::create(&elsewhere, &data).unwrap();
        println!(
            "the link's own volume {:?}, the one it leads to {:?}",
            volume(&root),
            volume(&elsewhere)
        );
        if cfg!(windows) {
            assert_ne!(volume(&root), volume(&elsewhere), "CI has two drives");
        }
        for at in [
            data.clone(),
            data.join("cache"),
            data.join("cache/overlay/missing"),
        ] {
            let (found, real) = (volume(&at).unwrap(), volume(&elsewhere).unwrap());
            assert_eq!(found.id, real.id, "{}", at.display());
            assert_eq!(space(&at).map(|s| s.size), space(&elsewhere).map(|s| s.size));
        }
        link::remove(&data).unwrap();
        std::fs::remove_dir_all(&root).ok();
        std::fs::remove_dir_all(&elsewhere).ok();
    }

    /// An install links build output into the game folder through the data folder's link when both are on one volume.
    #[cfg(any(windows, unix))]
    #[test]
    fn a_hard_link_made_through_a_folder_link_is_the_file_itself() {
        use crate::data::relocate::link;
        let root = std::env::temp_dir().join(format!("swofty-linked-hard-link-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let (moved, data, game) = (root.join("moved"), root.join("data"), root.join("game"));
        std::fs::create_dir_all(moved.join("cache")).unwrap();
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(moved.join("cache/built.bin"), b"built").unwrap();
        link::create(&moved, &data).unwrap();
        std::fs::hard_link(data.join("cache/built.bin"), game.join("placed.bin")).unwrap();
        assert!(file_id(&game.join("placed.bin")).is_some());
        assert_eq!(
            file_id(&game.join("placed.bin")),
            file_id(&moved.join("cache/built.bin"))
        );
        link::remove(&data).unwrap();
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn shows_gigabytes_as_windows_does() {
        assert_eq!(gb(3 << 30), "3.0");
        assert_eq!(gb(1288490189), "1.2");
    }
}
