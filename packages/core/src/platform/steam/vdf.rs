use std::ops::Range;

/// A KeyValues file as Steam reads it: a section keeps its entries in the file's order, and a key names the first
/// entry with that key in any case, as [`set_str`] finds it.
#[derive(Debug, Clone, PartialEq)]
pub enum Vdf {
    Str(String),
    Map(Vec<(String, Vdf)>),
}

impl Vdf {
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Map(m) => m
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v),
            Vdf::Str(_) => None,
        }
    }

    pub fn path(&self, keys: &[&str]) -> Option<&Vdf> {
        keys.iter().try_fold(self, |v, k| v.get(k))
    }

    pub fn str(&self) -> Option<&str> {
        match self {
            Vdf::Str(s) => Some(s),
            Vdf::Map(_) => None,
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = (&String, &Vdf)> {
        match self {
            Vdf::Map(m) => Some(m.iter().map(|(k, v)| (k, v))),
            Vdf::Str(_) => None,
        }
        .into_iter()
        .flatten()
    }
}

/// The byte order mark an editor can leave at the start of a file, read as a space.
const BOM: char = '\u{feff}';

#[derive(Debug, PartialEq)]
enum Token {
    Str(String),
    Open,
    Close,
}

fn tokens(src: &str) -> Option<Vec<Token>> {
    Some(spanned(src)?.into_iter().map(|(t, _)| t).collect())
}

/// The tokens of `src` with the bytes each one covers, quotes included.
fn spanned(src: &str) -> Option<Vec<(Token, Range<usize>)>> {
    let mut out = Vec::new();
    let mut chars = src.char_indices().peekable();
    let end = |chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>| {
        chars.peek().map_or(src.len(), |(i, _)| *i)
    };
    while let Some((at, c)) = chars.next() {
        match c {
            '{' => out.push((Token::Open, at..at + 1)),
            '}' => out.push((Token::Close, at..at + 1)),
            '/' if chars.peek().map(|(_, c)| *c) == Some('/') => {
                for (_, c) in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '"' => {
                let mut s = String::new();
                loop {
                    match chars.next()?.1 {
                        '"' => break,
                        '\\' => match chars.next().map(|(_, c)| c) {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(o) => s.push(o),
                            None => {}
                        },
                        o => s.push(o),
                    }
                }
                out.push((Token::Str(s), at..end(&mut chars)));
            }
            c if c.is_whitespace() || c == BOM => {}
            c => {
                let mut s = String::from(c);
                while let Some(&(_, n)) = chars.peek() {
                    if n.is_whitespace() || n == BOM || n == '{' || n == '}' || n == '"' {
                        break;
                    }
                    s.push(n);
                    chars.next();
                }
                out.push((Token::Str(s), at..end(&mut chars)));
            }
        }
    }
    Some(out)
}

pub fn parse(src: &str) -> Option<Vdf> {
    let toks = tokens(src)?;
    let mut pos = 0;
    let root = map(&toks, &mut pos, false)?;
    Some(Vdf::Map(root))
}

fn map(toks: &[Token], pos: &mut usize, nested: bool) -> Option<Vec<(String, Vdf)>> {
    let mut m = Vec::new();
    while *pos < toks.len() {
        match &toks[*pos] {
            Token::Close => {
                *pos += 1;
                return nested.then_some(m);
            }
            Token::Str(k) => {
                *pos += 1;
                match toks.get(*pos)? {
                    Token::Open => {
                        *pos += 1;
                        m.push((k.clone(), Vdf::Map(map(toks, pos, true)?)));
                    }
                    Token::Str(v) => {
                        *pos += 1;
                        m.push((k.clone(), Vdf::Str(v.clone())));
                    }
                    Token::Close => return None,
                }
            }
            Token::Open => return None,
        }
    }
    (!nested).then_some(m)
}

/// An entry of a file as [`set_str`] reads it: its key and where its value is.
struct Entry {
    key: String,
    value: Spot,
}

enum Spot {
    /// The bytes of a string value, quotes included.
    Str(Range<usize>),
    /// A section: where its `}` is, and its entries.
    Map { close: usize, entries: Vec<Entry> },
}

fn entries(toks: &[(Token, Range<usize>)], pos: &mut usize) -> Option<(Vec<Entry>, Option<usize>)> {
    let mut out = Vec::new();
    while let Some((tok, span)) = toks.get(*pos) {
        *pos += 1;
        match tok {
            Token::Close => return Some((out, Some(span.start))),
            Token::Open => return None,
            Token::Str(key) => match toks.get(*pos)? {
                (Token::Open, _) => {
                    *pos += 1;
                    let (inner, close) = entries(toks, pos)?;
                    out.push(Entry {
                        key: key.clone(),
                        value: Spot::Map {
                            close: close?,
                            entries: inner,
                        },
                    });
                }
                (Token::Str(_), value) => {
                    *pos += 1;
                    out.push(Entry {
                        key: key.clone(),
                        value: Spot::Str(value.clone()),
                    });
                }
                (Token::Close, _) => return None,
            },
        }
    }
    Some((out, None))
}

/// `text` as a quoted string, as Steam writes it.
pub fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `src` with the string at `path` set to `value` and every other byte as it was: the value is replaced where it
/// is, or the key, and any section of `path` missing, goes in at the end of the innermost section there, indented
/// with tabs as Steam writes its files. None when `src` doesn't read as a file, or `path` names a section where it
/// needs a string or a string where it needs a section.
pub fn set_str(src: &str, path: &[&str], value: &str) -> Option<String> {
    let toks = spanned(src)?;
    let mut pos = 0;
    let (root, close) = entries(&toks, &mut pos)?;
    if close.is_some() {
        return None;
    }
    let (last, sections) = path.split_last()?;
    let (mut list, mut close, mut depth) = (&root, src.len(), 0);
    for (i, key) in sections.iter().enumerate() {
        match list.iter().find(|e| e.key.eq_ignore_ascii_case(key)) {
            Some(Entry {
                value: Spot::Map { close: c, entries },
                ..
            }) => {
                list = entries;
                close = *c;
                depth += 1;
            }
            Some(_) => return None,
            None => return Some(insert(src, close, depth, &sections[i..], last, value)),
        }
    }
    match list.iter().find(|e| e.key.eq_ignore_ascii_case(last)) {
        Some(Entry {
            value: Spot::Str(span),
            ..
        }) => Some(format!(
            "{}{}{}",
            &src[..span.start],
            quote(value),
            &src[span.end..]
        )),
        Some(_) => None,
        None => Some(insert(src, close, depth, &[], last, value)),
    }
}

/// `src` with `key` set to `value` inside the `sections` that don't exist yet, put in before the `}` at `close`
/// of a section whose entries are `depth` tabs in.
fn insert(src: &str, close: usize, depth: usize, sections: &[&str], key: &str, value: &str) -> String {
    let tabs = |d: usize| "\t".repeat(d);
    let mut block = String::new();
    for (i, s) in sections.iter().enumerate() {
        block += &format!("{}{}\n{}{{\n", tabs(depth + i), quote(s), tabs(depth + i));
    }
    block += &format!(
        "{}{}\t\t{}\n",
        tabs(depth + sections.len()),
        quote(key),
        quote(value)
    );
    for i in (0..sections.len()).rev() {
        block += &format!("{}}}\n", tabs(depth + i));
    }
    let line = src[..close].rfind('\n').map_or(0, |i| i + 1);
    let at = match src[line..close].trim().is_empty() {
        true => line,
        false => {
            block.insert(0, '\n');
            close
        }
    };
    if at == src.len() && !src.is_empty() && !src.ends_with('\n') {
        block.insert(0, '\n');
    }
    format!("{}{block}{}", &src[..at], &src[at..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_libraryfolders() {
        let v = parse(
            r#""libraryfolders"
            {
                "0" { "path" "/home/u/.local/share/Steam" "apps" { "228980" "1" } }
                // comment
                "1" { "path" "/mnt/games/SteamLibrary" "apps" { "3059520" "1234" } }
            }"#,
        )
        .unwrap();
        let lf = v.get("libraryfolders").unwrap();
        let paths: Vec<&str> = lf.entries().filter_map(|(_, e)| e.get("path")?.str()).collect();
        assert_eq!(paths, ["/home/u/.local/share/Steam", "/mnt/games/SteamLibrary"]);
        assert_eq!(
            lf.path(&["1", "Apps", "3059520"]).and_then(Vdf::str),
            Some("1234")
        );
    }

    #[test]
    fn handles_escapes() {
        let v = parse(r#""a" { "LaunchOptions" "\"x\" %command%" }"#).unwrap();
        assert_eq!(
            v.path(&["a", "launchoptions"]).and_then(Vdf::str),
            Some("\"x\" %command%")
        );
    }

    const LOCALCONFIG: &str = "\"UserLocalConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"apps\"\n\t\t\t\t{\n\t\t\t\t\t\"323190\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"PROTON_LOG=1 %command%\"\n\t\t\t\t\t\t\"Playtime\"\t\t\"1681\"\n\t\t\t\t\t}\n\t\t\t\t\t\"728880\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LastPlayed\"\t\t\"1795954600\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n\t\"streaming_v2\"\n\t{\n\t\t\"EnableStreaming\"\t\t\"1\"\n\t}\n}\n";

    const APP: [&str; 7] = [
        "UserLocalConfigStore",
        "Software",
        "Valve",
        "Steam",
        "apps",
        "728880",
        "LaunchOptions",
    ];

    fn launch_options(src: &str, app: &str) -> Option<String> {
        let mut path = APP;
        path[5] = app;
        parse(src)?.path(&path).and_then(Vdf::str).map(str::to_owned)
    }

    #[test]
    fn a_string_is_set_where_it_is_and_every_other_byte_stays() {
        let mut path = APP;
        path[5] = "323190";
        let out = set_str(LOCALCONFIG, &path, "\"/opt/swofty\" run -- %command%").unwrap();
        assert_eq!(
            out,
            LOCALCONFIG.replace(
                "\"PROTON_LOG=1 %command%\"",
                "\"\\\"/opt/swofty\\\" run -- %command%\""
            )
        );
        assert_eq!(
            launch_options(&out, "323190").as_deref(),
            Some("\"/opt/swofty\" run -- %command%")
        );
        assert_eq!(
            set_str(&out, &path, "PROTON_LOG=1 %command%").unwrap(),
            LOCALCONFIG
        );
    }

    #[test]
    fn a_missing_key_goes_in_at_the_end_of_its_section_with_steam_s_tabs() {
        let out = set_str(LOCALCONFIG, &APP, "a \\ b").unwrap();
        assert_eq!(
            out,
            LOCALCONFIG.replace(
                "\t\t\t\t\t\t\"LastPlayed\"\t\t\"1795954600\"\n",
                "\t\t\t\t\t\t\"LastPlayed\"\t\t\"1795954600\"\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"a \\\\ b\"\n"
            )
        );
        assert_eq!(launch_options(&out, "728880").as_deref(), Some("a \\ b"));
        assert_eq!(
            launch_options(&out, "323190").as_deref(),
            Some("PROTON_LOG=1 %command%")
        );
    }

    #[test]
    fn missing_sections_are_made_inside_the_deepest_one_there() {
        let src = LOCALCONFIG.replace(
            "\t\t\t\t\t\"728880\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LastPlayed\"\t\t\"1795954600\"\n\t\t\t\t\t}\n",
            "",
        );
        let out = set_str(&src, &APP, "x %command%").unwrap();
        assert!(
            out.contains(
                "\t\t\t\t\t}\n\t\t\t\t\t\"728880\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"x %command%\"\n\t\t\t\t\t}\n\t\t\t\t}\n"
            ),
            "{out}"
        );
        assert_eq!(launch_options(&out, "728880").as_deref(), Some("x %command%"));
        let bare = "\"UserLocalConfigStore\"\n{\n\t\"friends\"\t\t\"1\"\n}\n";
        let out = set_str(bare, &APP, "y").unwrap();
        assert_eq!(launch_options(&out, "728880").as_deref(), Some("y"));
        assert!(
            out.starts_with("\"UserLocalConfigStore\"\n{\n\t\"friends\"\t\t\"1\"\n\t\"Software\"\n\t{\n")
        );
        assert!(out.ends_with("\t}\n}\n"), "{out}");
    }

    #[test]
    fn keys_are_read_in_the_file_s_order_and_the_first_in_any_case_is_the_one_set() {
        let src = "\"s\"\n{\n\t\"apps\"\n\t{\n\t\t\"b\"\t\t\"1\"\n\t\t\"B\"\t\t\"2\"\n\t}\n\t\"Apps\"\n\t{\n\t\t\"a\"\t\t\"3\"\n\t}\n}\n";
        let v = parse(src).unwrap();
        let apps = v.get("s").unwrap().get("APPS").unwrap();
        assert_eq!(apps.get("b").and_then(Vdf::str), Some("1"));
        assert_eq!(
            v.path(&["s", "apps", "a"]),
            None,
            "a is in the second apps, which Steam doesn't read"
        );
        let keys: Vec<&str> = apps.entries().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["b", "B"]);
        for path in [["s", "Apps", "B"], ["s", "apps", "a"]] {
            let out = set_str(src, &path, "x").unwrap();
            assert_eq!(
                parse(&out).unwrap().path(&path).and_then(Vdf::str),
                Some("x"),
                "{out}"
            );
        }
    }

    #[test]
    fn a_byte_order_mark_before_the_file_reads_as_a_space_and_stays() {
        let src = format!("{BOM}\"a\"\n{{\n\t\"b\"\t\t\"1\"\n}}\n");
        assert_eq!(
            parse(&src).unwrap().path(&["a", "b"]).and_then(Vdf::str),
            Some("1")
        );
        assert_eq!(
            set_str(&src, &["a", "b"], "2").unwrap(),
            src.replace("\"1\"", "\"2\"")
        );
    }

    #[test]
    fn a_section_where_a_string_should_be_or_a_broken_file_is_left_alone() {
        let mut path = APP;
        path[6] = "LastPlayed";
        path[5] = "728880";
        assert!(set_str(LOCALCONFIG, &path[..6], "x").is_none());
        assert!(set_str("\"a\" { \"b\" ", &["a", "b"], "x").is_none());
        assert!(set_str("\"a\" { } }", &["a", "b"], "x").is_none());
        assert_eq!(
            set_str("\"a\" { \"b\" \"1\" }", &["a", "b"], "2").as_deref(),
            Some("\"a\" { \"b\" \"2\" }")
        );
    }
}

#[cfg(test)]
mod regression_steam_truncated {
    use super::*;
    #[test]
    fn steam_truncated() {
        for src in ["key \"partial", "section { key value", "key value }"] {
            assert!(parse(src).is_none());
            assert!(set_str(src, &["key"], "new").is_none());
        }
    }
}
