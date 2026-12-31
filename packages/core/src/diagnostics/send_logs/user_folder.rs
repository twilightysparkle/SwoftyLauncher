//! Keeping the name of a user's folder out of a bundle: `C:\Users\<user>\...`, `/home/<user>/...`, the same
//! `<user>` the core and the launcher's own log write. Only a part of a path is ever replaced, so a name that is
//! also a word stays where it is one. Works on bytes: what isn't such a part is left exactly as it was, valid
//! UTF-8 or not. The core's `log_scrub.h` follows the same rules for loader.log as it writes it.

use super::Entry;

const USER: &[u8] = b"<user>";
/// Folders that name nobody.
const NOBODY: [&[u8]; 3] = [b"steamuser", b"public", USER];
/// Names too common as folders of ours, of the game's and of Windows to be replaced wherever a path has them; a
/// folder of users' folders still hides them.
const COMMON: [&str; 17] = [
    "swofty",
    "steam",
    "game",
    "games",
    "user",
    "users",
    "home",
    "data",
    "media",
    "common",
    "windows",
    "local",
    "mods",
    "logs",
    "desktop",
    "documents",
    "appdata",
];

fn separator(c: u8) -> bool {
    c == b'\\' || c == b'/'
}

fn separators(text: &[u8]) -> usize {
    text.iter().take_while(|&&c| separator(c)).count()
}

fn starts(text: &[u8], word: &[u8]) -> bool {
    text.len() >= word.len() && text[..word.len()].eq_ignore_ascii_case(word)
}

/// Whether a name can end before what follows it.
fn ends_here(rest: &[u8]) -> bool {
    let joins = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'~') || c >= 0x80;
    match rest {
        [] => true,
        [b'.', next, ..] => !joins(*next),
        [c, ..] => !joins(*c),
    }
}

/// A name of this computer's user and the stem its 8.3 short name starts with (`USERNA` of `USERNA~1`).
struct Known<'a> {
    name: &'a [u8],
    stem: Vec<u8>,
}

impl<'a> Known<'a> {
    fn new(name: &'a str) -> Self {
        let name = name.as_bytes();
        let stem = name
            .iter()
            .copied()
            .filter(|&c| c != b' ' && c != b'.')
            .take(6)
            .collect();
        Self { name, stem }
    }
}

/// The length of one of `names`, whole or as its short name, at the start of `text`.
fn known(text: &[u8], names: &[Known]) -> Option<usize> {
    names.iter().find_map(|Known { name, stem }| {
        if starts(text, name) && ends_here(&text[name.len()..]) {
            return Some(name.len());
        }
        if stem.len() < 3 || !starts(text, stem) || text.get(stem.len()) != Some(&b'~') {
            return None;
        }
        let digits = text[stem.len() + 1..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count();
        let len = stem.len() + 1 + digits;
        (digits > 0 && ends_here(&text[len..])).then_some(len)
    })
}

/// Whether what follows the separators from `at` to `first` is a JSON escape such as `\n`, not the start of a
/// name: replacing it would leave an escape that doesn't parse. A path in JSON has its backslashes doubled.
fn escape(text: &[u8], at: usize, first: usize) -> bool {
    let backslashes = text[at..first].iter().rev().take_while(|&&c| c == b'\\').count();
    backslashes % 2 == 1 && text.get(first).is_some_and(|c| b"bfnrtu".contains(c))
}

/// Where the user folder's name is, after the run of separators at `at`: its start and length.
fn name_after(text: &[u8], at: usize, names: &[Known], json: bool) -> Option<(usize, usize)> {
    let first = at + separators(&text[at..]);
    if !(json && escape(text, at, first))
        && let Some(len) = known(&text[first..], names)
    {
        return Some((first, len));
    }
    let before = at.checked_sub(1).map_or(b' ', |i| text[i]);
    let drive = before == b':'
        && at >= 2
        && text[at - 2].is_ascii_alphabetic()
        && (at < 3 || !text[at - 3].is_ascii_alphabetic());
    let rooted = drive
        || matches!(
            before,
            b' ' | b'"' | b'\'' | b'(' | b'=' | b'[' | b'\t' | b'\n' | b'\r'
        )
        || (at >= 5 && text[at - 5..at].eq_ignore_ascii_case(b"unix:"));
    let rest = &text[first..];
    let folder = |word: &[u8]| starts(rest, word).then_some(word.len());
    let mut len = folder(b"users")
        .or_else(|| folder(b"documents and settings"))
        .filter(|_| text[at] == b'\\' || drive);
    if len.is_none() && rooted {
        len = folder(b"home").or_else(|| folder(b"media"));
    }
    let mut from = first;
    if len.is_none() && starts(rest, b"run") && rest.get(3).is_some_and(|&c| separator(c)) {
        from += 3 + separators(&rest[3..]);
        len = starts(&text[from..], b"media").then_some(5);
    }
    let end = from + len?;
    if !text.get(end).is_some_and(|&c| separator(c)) {
        return None;
    }
    let name = end + separators(&text[end..]);
    let len = known(&text[name..], names).unwrap_or_else(|| {
        text[name..]
            .iter()
            .take_while(|&&c| !separator(c) && !matches!(c, b'"' | b':' | b'\n' | b'\r'))
            .count()
    });
    let found = &text[name..name + len];
    (len > 0 && !NOBODY.iter().any(|n| found.eq_ignore_ascii_case(n))).then_some((name, len))
}

#[cfg(test)]
pub(crate) fn hide_user_folders(text: &[u8], names: &[String]) -> Option<Vec<u8>> {
    hide(text, names, false)
}

/// `text` with every user folder's name as `<user>`; `None` when it holds none. `names` are the names of this
/// computer's user, replaced as any part of a path. `json` keeps the escapes of a JSON document whole.
fn hide(text: &[u8], names: &[String], json: bool) -> Option<Vec<u8>> {
    let names: Vec<Known> = names.iter().map(|n| Known::new(n)).collect();
    let mut out = Vec::new();
    let mut copied = 0;
    let mut at = 0;
    while at < text.len() {
        if !separator(text[at]) || (at > 0 && separator(text[at - 1])) {
            at += 1;
            continue;
        }
        match name_after(text, at, &names, json) {
            Some((name, len)) => {
                out.extend_from_slice(&text[copied..name]);
                out.extend_from_slice(USER);
                copied = name + len;
                at = copied;
            }
            None => at += 1,
        }
    }
    (copied > 0).then(|| {
        out.extend_from_slice(&text[copied..]);
        out
    })
}

/// The names worth looking for among `found`, such as the folder `%USERPROFILE%` ends in, longest first.
pub(crate) fn names_from(found: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut names: Vec<String> = found
        .into_iter()
        .filter_map(|v| v.rsplit(['\\', '/']).find(|p| !p.is_empty()).map(str::to_owned))
        .filter(|n| {
            n.len() >= 3
                && !COMMON.iter().any(|c| n.eq_ignore_ascii_case(c))
                && !NOBODY.iter().any(|x| n.as_bytes().eq_ignore_ascii_case(x))
        })
        .collect();
    names.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    names.dedup();
    names
}

/// This computer's user, as its folders and Wine name them.
pub(super) fn this_user() -> Vec<String> {
    names_from(
        ["USERPROFILE", "USERNAME", "HOME", "USER", "WINEUSERNAME"]
            .iter()
            .filter_map(|v| std::env::var(v).ok()),
    )
}

/// The variables of a session's `env.txt` that hold the user's name by itself.
const NAME_VARIABLES: [&[u8]; 4] = [b"USER", b"LOGNAME", b"USERNAME", b"WINEUSERNAME"];

/// `env` with the value of each of those as `<user>`; `None` when it has none.
fn hide_name_variables(env: &[u8]) -> Option<Vec<u8>> {
    let mut changed = false;
    let mut out = Vec::with_capacity(env.len());
    for line in env.split_inclusive(|&c| c == b'\n') {
        let end = line.len()
            - line
                .iter()
                .rev()
                .take_while(|&&c| c == b'\n' || c == b'\r')
                .count();
        let equals = line[..end].iter().position(|&c| c == b'=');
        match equals {
            Some(i)
                if NAME_VARIABLES.iter().any(|v| line[..i].eq_ignore_ascii_case(v))
                    && !matches!(&line[i + 1..end], b"" | USER) =>
            {
                out.extend_from_slice(&line[..=i]);
                out.extend_from_slice(USER);
                out.extend_from_slice(&line[end..]);
                changed = true;
            }
            _ => out.extend_from_slice(line),
        }
    }
    changed.then_some(out)
}

/// Hides the user folder in a bundle's text file. Whatever goes wrong, the file stays as it was and its note says
/// so. A minidump and other binary files stay as they are.
pub(super) fn clean(entry: &mut Entry, names: &[String]) {
    let kind = entry.path.rsplit('.').next().unwrap_or_default();
    if ["dmp", "png", "jpg", "zip", "bin"]
        .iter()
        .any(|k| kind.eq_ignore_ascii_case(k))
    {
        return;
    }
    let failed = if entry.data.starts_with(&[0xff, 0xfe]) || entry.data.starts_with(&[0xfe, 0xff]) {
        Some("it is UTF-16 text")
    } else {
        let json = ["json", "jsonl"].iter().any(|k| kind.eq_ignore_ascii_case(k));
        let env = entry.path.rsplit('/').next() == Some("env.txt");
        let cleaned = std::panic::catch_unwind(|| {
            let variables = env.then(|| hide_name_variables(&entry.data)).flatten();
            hide(variables.as_deref().unwrap_or(&entry.data), names, json).or(variables)
        });
        match cleaned {
            Ok(Some(data)) => {
                entry.data = data;
                None
            }
            Ok(None) => None,
            Err(_) => Some("the cleaning failed"),
        }
    };
    if let Some(why) = failed {
        let said = format!("sent with the user folder as it is: {why}");
        entry.note = Some(match entry.note.take() {
            Some(note) => format!("{note}, {said}"),
            None => said,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        names_from(list.iter().map(|s| (*s).to_owned()))
    }

    fn hidden(text: &str, user: &[&str]) -> String {
        hide_user_folders(text.as_bytes(), &names(user))
            .map_or_else(|| text.to_owned(), |v| String::from_utf8(v).unwrap())
    }

    #[track_caller]
    fn becomes(text: &str, user: &[&str], want: &str) {
        assert_eq!(hidden(text, user), want, "{text}");
    }

    #[track_caller]
    fn kept(text: &str, user: &[&str]) {
        assert_eq!(hide_user_folders(text.as_bytes(), &names(user)), None, "{text}");
    }

    #[test]
    fn windows_and_proton_paths_in_any_case() {
        becomes(
            r"exe  C:\Users\Jane Doe\Games\F1 25\F1_25.exe, 1 bytes",
            &[],
            r"exe  C:\Users\<user>\Games\F1 25\F1_25.exe, 1 bytes",
        );
        becomes(
            "c:/USERS/jane/AppData and {\"dir\":\"C:\\\\Users\\\\jane\\\\x\"}",
            &[],
            "c:/USERS/<user>/AppData and {\"dir\":\"C:\\\\Users\\\\<user>\\\\x\"}",
        );
        becomes(
            r"log: Z:\home\jane\.local\share\swofty\native.log",
            &[],
            r"log: Z:\home\<user>\.local\share\swofty\native.log",
        );
        becomes(
            "[/home/jane/a]\t/home/jane/b unix:/home/jane/c Z:\\run\\media\\jane\\d",
            &[],
            "[/home/<user>/a]\t/home/<user>/b unix:/home/<user>/c Z:\\run\\media\\<user>\\d",
        );
        kept(r"C:\users\steamuser\AppData and C:\Users\Public\x", &[]);
        kept("GET http://127.0.0.1/users/list and ui/home/screen.gfx", &[]);
        kept(r"C:\Users\<user>\x", &["jane"]);
    }

    #[test]
    fn short_names() {
        becomes(r"C:\Users\USERNA~1\AppData", &[], r"C:\Users\<user>\AppData");
        becomes(
            r"D:\Mods\JANEDO~2\x and D:\Mods\janedo~1",
            &[r"C:\Users\Jane Doe"],
            r"D:\Mods\<user>\x and D:\Mods\<user>",
        );
        kept(r"D:\Mods\JANEDOE~x", &[r"C:\Users\Jane Doe"]);
    }

    #[test]
    fn a_known_name_ends_where_it_ends_and_covers_a_moved_folder() {
        becomes(
            r"C:\Users\Jane Doe is not writable",
            &[r"C:\Users\Jane Doe"],
            r"C:\Users\<user> is not writable",
        );
        becomes(
            r"state in E:\Stuff\jane\Swofty\ and E:\Stuff\JANE, moved",
            &["/home/jane"],
            r"state in E:\Stuff\<user>\Swofty\ and E:\Stuff\<user>, moved",
        );
        kept(r"E:\Stuff\janet\x and E:\jane.txt and E:\my-jane\y", &["jane"]);
    }

    #[test]
    fn a_name_that_is_a_word_is_only_replaced_as_a_part_of_a_path() {
        becomes(
            r"will the car start? D:\saves\will\car.sav, as you will",
            &["will"],
            r"will the car start? D:\saves\<user>\car.sav, as you will",
        );
        kept(r"D:\Swofty\game\data", &["swofty"]);
        becomes(r"C:\Users\swofty\x", &["swofty"], r"C:\Users\<user>\x");
    }

    #[test]
    fn a_very_long_line_and_bytes_that_are_not_text() {
        let long = format!(
            "{}C:\\Users\\jane\\{}",
            "\\a".repeat(1 << 19),
            "b".repeat(1 << 20)
        );
        assert_eq!(hidden(&long, &[]), long.replace("\\jane\\", "\\<user>\\"));
        kept(&"\\userz".repeat(100_000), &["jane"]);

        let mut data = b"\xff\x00\x80 C:\\Users\\jane\\x \xc3\x28".to_vec();
        data.push(0);
        let cleaned = hide_user_folders(&data, &[]).unwrap();
        assert_eq!(cleaned, b"\xff\x00\x80 C:\\Users\\<user>\\x \xc3\x28\x00");
    }

    fn sent(path: &str, data: &str, user: &[&str]) -> String {
        let mut entry = Entry {
            path: path.into(),
            data: data.as_bytes().to_vec(),
            note: None,
        };
        clean(&mut entry, &names(user));
        String::from_utf8(entry.data).unwrap()
    }

    #[test]
    fn env_txt_goes_without_the_variables_that_name_the_user() {
        let env = "USER=jane\nLOGNAME=jane\r\nUSERNAME=Jane Doe\nWINEUSERNAME=jane\nUSERPROFILE=C:\\users\\steamuser\n\
                   HOME=/home/jane\nSTEAM_USER=1\nUSER=\nLOGNAME=jo";
        assert_eq!(
            sent("sessions/20261020-090000/env.txt", env, &[]),
            "USER=<user>\nLOGNAME=<user>\r\nUSERNAME=<user>\nWINEUSERNAME=<user>\nUSERPROFILE=C:\\users\\steamuser\n\
             HOME=/home/<user>\nSTEAM_USER=1\nUSER=\nLOGNAME=<user>"
        );
        assert_eq!(sent("game/loader.log", "USER=jane", &[]), "USER=jane");
    }

    #[test]
    fn a_json_escape_is_not_taken_for_a_name() {
        let doc = r#"{"said":"hello\nina and\tina","dir":"E:\\nina\\x"}"#;
        let cleaned = sent("state/x.json", doc, &["nina", "tina"]);
        assert_eq!(cleaned, r#"{"said":"hello\nina and\tina","dir":"E:\\<user>\\x"}"#);
        serde_json::from_str::<serde_json::Value>(&cleaned).unwrap();
        assert_eq!(sent("game/loader.log", r"E:\nina\x", &["nina"]), r"E:\<user>\x");
    }

    #[test]
    fn a_file_it_cannot_clean_goes_as_it_was_and_says_so() {
        let utf16 = vec![0xff, 0xfe, b'C', 0];
        let mut entry = Entry {
            path: "ea-app/x.log".into(),
            data: utf16.clone(),
            note: Some("1 KB".into()),
        };
        clean(&mut entry, &[]);
        assert_eq!(entry.data, utf16);
        assert_eq!(
            entry.note.as_deref(),
            Some("1 KB, sent with the user folder as it is: it is UTF-16 text")
        );
        let dump = b"C:\\Users\\jane\\x".to_vec();
        let mut entry = Entry {
            path: "crash/crash-1.dmp".into(),
            data: dump.clone(),
            note: None,
        };
        clean(&mut entry, &[]);
        assert_eq!((entry.data, entry.note), (dump, None));
    }
}
