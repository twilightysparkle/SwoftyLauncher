//! Files the service writes in the data folder, opened so that a link someone put there is never followed.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

/// Never opens through a symbolic link or junction at the last part of the path.
pub fn no_follow(options: &mut OpenOptions) -> &mut OpenOptions {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT: a link is opened as itself, not as what it points at.
        options.custom_flags(0x0020_0000);
    }
    options
}

/// Whether `path` is a symbolic link or a junction.
pub fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// Removes a file or link left at `path`. A link to a folder goes as a link; what it points at stays.
pub fn remove_stale(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) if is_link(path) => std::fs::remove_dir(path),
        Err(e) => Err(e),
    }
}

/// Creates `path` as a new, empty file to write (and read, with `read`). Whatever was there, a file left over or
/// a link, is removed first, so nothing outside the folder is ever written.
pub fn create_fresh(path: &Path, read: bool) -> io::Result<File> {
    remove_stale(path)?;
    no_follow(OpenOptions::new().read(read).write(true).create_new(true)).open(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use std::io::Write;

    #[cfg(unix)]
    #[test]
    fn a_link_in_the_way_is_replaced_and_what_it_points_at_is_untouched() {
        let dir = TempDir::new("file-link");
        let outside = dir.path().join("outside.txt");
        std::fs::write(&outside, "keep").unwrap();
        let part = dir.path().join("x.part");
        std::os::unix::fs::symlink(&outside, &part).unwrap();
        assert!(is_link(&part));
        assert!(no_follow(OpenOptions::new().append(true)).open(&part).is_err());
        let mut file = create_fresh(&part, false).unwrap();
        file.write_all(b"new").unwrap();
        drop(file);
        assert!(!is_link(&part));
        assert_eq!(std::fs::read_to_string(&part).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "keep");
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_in_the_way_is_replaced_and_its_folder_is_untouched() {
        let dir = TempDir::new("file-junction");
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("keep.txt"), "keep").unwrap();
        let part = dir.path().join("x.part");
        let made = std::process::Command::new("cmd")
            .arg("/C")
            .arg("mklink")
            .arg("/J")
            .arg(&part)
            .arg(&outside)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        assert!(is_link(&part));
        let mut file = create_fresh(&part, false).unwrap();
        file.write_all(b"new").unwrap();
        drop(file);
        assert!(!is_link(&part));
        assert_eq!(std::fs::read_to_string(&part).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(outside.join("keep.txt")).unwrap(), "keep");
    }

    #[test]
    fn a_file_left_over_is_replaced() {
        let dir = TempDir::new("file-left");
        let part = dir.path().join("x.part");
        std::fs::write(&part, "old and long").unwrap();
        create_fresh(&part, true).unwrap().write_all(b"new").unwrap();
        assert_eq!(std::fs::read_to_string(&part).unwrap(), "new");
    }
}
