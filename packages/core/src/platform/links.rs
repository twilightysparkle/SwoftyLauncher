//! Registers `swofty://` links with the system for this user, so that a click on one in a browser or a chat opens
//! the launcher: a URL protocol key on Windows, a hidden desktop entry and the default handler on Linux.

use std::path::Path;

/// Set to `0` to keep a copy of the launcher from registering itself, as test runs of other builds do.
pub const ENV: &str = "SWOFTY_LINKS";

/// Whether the launcher at `exe` should open `swofty://` links: a release build that runs from a release folder
/// (`bin` beside `loader`), unless [`ENV`] says no.
pub fn wanted(exe: &Path) -> bool {
    if cfg!(debug_assertions) || std::env::var_os(ENV).is_some_and(|v| v == "0") {
        return false;
    }
    let Some(bin) = exe.parent().filter(|b| b.file_name().is_some_and(|n| n == "bin")) else {
        return false;
    };
    bin.parent()
        .is_some_and(|root| crate::addons::builtin::is_loader(&root.join("loader")))
}

/// Makes `exe` the program that opens `swofty://` links for this user, when [`wanted`]. Says what changed, if
/// anything.
pub fn register_current() -> Result<Option<String>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if !wanted(&exe) {
        return Ok(None);
    }
    register(&exe)
}

#[cfg(windows)]
pub fn register(exe: &Path) -> Result<Option<String>, String> {
    let exe = exe.display().to_string();
    let command = format!("\"{exe}\" \"%1\"");
    let key = format!(r"Software\Classes\{}", crate::catalog::shares::SCHEME);
    if win32::text(&format!(r"{key}\shell\open\command"), "").as_deref() == Some(command.as_str()) {
        return Ok(None);
    }
    win32::set(&key, "", "URL:Swofty Launcher")?;
    win32::set(&key, "URL Protocol", "")?;
    win32::set(&format!(r"{key}\DefaultIcon"), "", &format!("\"{exe}\",0"))?;
    win32::set(&format!(r"{key}\shell\open\command"), "", &command)?;
    Ok(Some(format!("swofty:// links now open {exe}")))
}

#[cfg(target_os = "linux")]
pub fn register(exe: &Path) -> Result<Option<String>, String> {
    let apps = applications_dir().ok_or("no home folder")?;
    let file = apps.join(linux::HANDLER);
    let entry = linux::entry(exe);
    let mut changed = Vec::new();
    if std::fs::read_to_string(&file).ok().as_deref() != Some(entry.as_str()) {
        std::fs::create_dir_all(&apps).map_err(|e| e.to_string())?;
        std::fs::write(&file, &entry).map_err(|e| format!("couldn't write {}: {e}", file.display()))?;
        std::process::Command::new("update-desktop-database")
            .arg(&apps)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .ok();
        changed.push(format!("wrote {}", file.display()));
    }
    let list = config_dir().ok_or("no home folder")?.join("mimeapps.list");
    // A linked list is kept by a tool such as home-manager; replacing the link would break it, and the hidden entry
    // still names itself a handler for the links.
    let managed = list.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink());
    // A list that is there but can't be read as text is left as it is.
    let text = match std::fs::read_to_string(&list) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(String::new()),
        Err(_) => None,
    };
    if let Some(next) = text.as_deref().and_then(linux::with_default).filter(|_| !managed) {
        if let Some(dir) = list.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let part = list.with_extension("list.swofty");
        std::fs::write(&part, next)
            .and_then(|_| std::fs::rename(&part, &list))
            .map_err(|e| format!("couldn't write {}: {e}", list.display()))?;
        changed.push(format!("made it the default in {}", list.display()));
    }
    Ok((!changed.is_empty()).then(|| format!("swofty:// links: {}", changed.join(", "))))
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn register(_: &Path) -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(target_os = "linux")]
fn home() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(std::path::PathBuf::from)
}

#[cfg(target_os = "linux")]
fn applications_dir() -> Option<std::path::PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|d| !d.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| home().map(|h| h.join(".local/share")))?;
    Some(data.join("applications"))
}

#[cfg(target_os = "linux")]
fn config_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| home().map(|h| h.join(".config")))
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod linux {
    use std::path::Path;

    pub const HANDLER: &str = "net.swofty.ModLauncher-links.desktop";
    pub const MIME: &str = "x-scheme-handler/swofty";
    const DEFAULTS: &str = "[Default Applications]";

    /// The hidden desktop entry that opens `swofty://` links with `exe`.
    pub fn entry(exe: &Path) -> String {
        let root = exe.parent().and_then(Path::parent);
        let icon = root
            .map(|root| root.join("share/icons/hicolor/256x256/apps/net.swofty.ModLauncher.png"))
            .filter(|icon| icon.is_file())
            .map_or_else(
                || "net.swofty.ModLauncher".to_owned(),
                |icon| icon.display().to_string(),
            );
        let path = root
            .map(|root| format!("Path={}\n", root.display()))
            .unwrap_or_default();
        format!(
            "[Desktop Entry]\nType=Application\nName=Swofty Launcher\nComment=Opens swofty:// links\n\
             Exec={} %u\n{path}Icon={icon}\nTerminal=false\nNoDisplay=true\nMimeType={MIME};\n\
             StartupWMClass=net.swofty.ModLauncher\n",
            quote(&exe.display().to_string()),
        )
    }

    /// An `Exec` argument as the desktop entry format asks: quoted only when it holds a character the format reserves.
    /// The plain `xdg-open` of a desktop without GNOME or KDE runs the first word of `Exec` as it stands, so a quoted
    /// path that needs no quotes would leave it with no program to start.
    pub fn quote(arg: &str) -> String {
        let reserved = |c: char| c.is_whitespace() || "\"'\\><~|&;$*?#()`".contains(c);
        if !arg.is_empty() && !arg.chars().any(reserved) {
            return arg.replace('%', "%%");
        }
        let mut out = String::from("\"");
        for c in arg.chars() {
            match c {
                '"' | '`' | '$' | '\\' => {
                    out.push('\\');
                    out.push(c);
                }
                '%' => out.push_str("%%"),
                c => out.push(c),
            }
        }
        out.push('"');
        out
    }

    /// `mimeapps.list` with the hidden entry as the default for `swofty://` links, when it names no handler for them
    /// yet; a handler someone chose stays.
    pub fn with_default(text: &str) -> Option<String> {
        let mut section = "";
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                section = line;
            } else if section == DEFAULTS
                && let Some((key, _)) = line.split_once('=')
                && key.trim() == MIME
            {
                return None;
            }
        }
        let wanted = format!("{MIME}={HANDLER}");
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        match lines.iter().position(|l| l.trim() == DEFAULTS) {
            Some(at) => lines.insert(at + 1, wanted),
            None => {
                if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                    lines.push(String::new());
                }
                lines.push(DEFAULTS.to_owned());
                lines.push(wanted);
            }
        }
        Some(lines.join("\n") + "\n")
    }
}

#[cfg(windows)]
mod win32 {
    use std::ffi::c_void;

    const HKEY_CURRENT_USER: u32 = 0x8000_0001;
    const KEY_READ: u32 = 0x2_0019;
    const KEY_WRITE: u32 = 0x2_0006;
    const REG_SZ: u32 = 1;
    const ERROR_SUCCESS: i32 = 0;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegCreateKeyExW(
            key: *mut c_void,
            sub: *const u16,
            reserved: u32,
            class: *const u16,
            options: u32,
            sam: u32,
            security: *const c_void,
            out: *mut *mut c_void,
            disposition: *mut u32,
        ) -> i32;
        fn RegOpenKeyExW(
            key: *mut c_void,
            sub: *const u16,
            options: u32,
            sam: u32,
            out: *mut *mut c_void,
        ) -> i32;
        fn RegQueryValueExW(
            key: *mut c_void,
            name: *const u16,
            reserved: *mut u32,
            kind: *mut u32,
            data: *mut u8,
            len: *mut u32,
        ) -> i32;
        fn RegSetValueExW(
            key: *mut c_void,
            name: *const u16,
            reserved: u32,
            kind: u32,
            data: *const u8,
            len: u32,
        ) -> i32;
        fn RegCloseKey(key: *mut c_void) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn hkcu() -> *mut c_void {
        HKEY_CURRENT_USER as i32 as isize as *mut c_void
    }

    /// The REG_SZ value `name` of `key` under HKEY_CURRENT_USER.
    pub fn text(key: &str, name: &str) -> Option<String> {
        let (sub, name) = (wide(key), wide(name));
        let mut handle = std::ptr::null_mut();
        // SAFETY: `sub` is NUL-terminated and outlives the call; `handle` is written on success only.
        if unsafe { RegOpenKeyExW(hkcu(), sub.as_ptr(), 0, KEY_READ, &mut handle) } != ERROR_SUCCESS {
            return None;
        }
        let mut data = vec![0u16; 1024];
        let (mut kind, mut len) = (0u32, (data.len() * 2) as u32);
        // SAFETY: `data` holds `len` bytes, `name` is NUL-terminated; the handle came from RegOpenKeyExW.
        let status = unsafe {
            RegQueryValueExW(
                handle,
                name.as_ptr(),
                std::ptr::null_mut(),
                &mut kind,
                data.as_mut_ptr().cast(),
                &mut len,
            )
        };
        // SAFETY: the handle is open and closed once.
        unsafe { RegCloseKey(handle) };
        if status != ERROR_SUCCESS || kind != REG_SZ {
            return None;
        }
        let text = &data[..(len as usize / 2).min(data.len())];
        let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
        Some(String::from_utf16_lossy(&text[..end]))
    }

    /// Sets the REG_SZ value `name` of `key` under HKEY_CURRENT_USER, making the key if it is missing.
    pub fn set(key: &str, name: &str, value: &str) -> Result<(), String> {
        let (sub, name_w, data) = (wide(key), wide(name), wide(value));
        let mut handle = std::ptr::null_mut();
        // SAFETY: `sub` is NUL-terminated and outlives the call; the optional arguments are null.
        let status = unsafe {
            RegCreateKeyExW(
                hkcu(),
                sub.as_ptr(),
                0,
                std::ptr::null(),
                0,
                KEY_WRITE,
                std::ptr::null(),
                &mut handle,
                std::ptr::null_mut(),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!("couldn't open HKCU\\{key}: error {status}"));
        }
        // SAFETY: `data` holds the NUL-terminated UTF-16 value, its length given in bytes.
        let status = unsafe {
            RegSetValueExW(
                handle,
                name_w.as_ptr(),
                0,
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        };
        // SAFETY: the handle came from RegCreateKeyExW and is closed once.
        unsafe { RegCloseKey(handle) };
        match status {
            ERROR_SUCCESS => Ok(()),
            e => Err(format!("couldn't set HKCU\\{key}\\{name}: error {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::linux::{HANDLER, entry, quote, with_default};
    use std::path::Path;

    #[test]
    fn the_hidden_entry_opens_links_with_this_copy() {
        let plain = entry(Path::new(
            "/home/jo/.local/share/swofty-launcher/bin/swofty-launcher",
        ));
        assert!(plain.contains("Exec=/home/jo/.local/share/swofty-launcher/bin/swofty-launcher %u\n"));
        assert_eq!(
            quote("/opt/sl-100%/bin/swofty-launcher"),
            "/opt/sl-100%%/bin/swofty-launcher"
        );
        let entry = entry(Path::new("/opt/Swofty Launcher/bin/swofty-launcher"));
        assert!(entry.contains("Exec=\"/opt/Swofty Launcher/bin/swofty-launcher\" %u\n"));
        assert!(entry.contains("MimeType=x-scheme-handler/swofty;\n"));
        assert!(entry.contains("NoDisplay=true\n"));
        assert!(entry.contains("Path=/opt/Swofty Launcher\n"));
        assert_eq!(quote("/a/100%$x\""), "\"/a/100%%\\$x\\\"\"");
    }

    #[test]
    fn the_default_is_added_once_and_a_chosen_handler_stays() {
        let line = format!("x-scheme-handler/swofty={HANDLER}");
        assert_eq!(
            with_default("").unwrap(),
            format!("[Default Applications]\n{line}\n")
        );
        let theirs =
            "[Added Associations]\ntext/plain=a.desktop\n\n[Default Applications]\ntext/html=b.desktop\n";
        let added = with_default(theirs).unwrap();
        assert_eq!(
            added,
            format!(
                "[Added Associations]\ntext/plain=a.desktop\n\n[Default Applications]\n{line}\ntext/html=b.desktop\n"
            )
        );
        assert_eq!(with_default(&added), None);
        assert_eq!(
            with_default("[Default Applications]\nx-scheme-handler/swofty = other.desktop\n"),
            None
        );
        assert_eq!(
            with_default("[Added Associations]\nx-scheme-handler/swofty=other.desktop").unwrap(),
            format!(
                "[Added Associations]\nx-scheme-handler/swofty=other.desktop\n\n[Default Applications]\n{line}\n"
            )
        );
    }
}
