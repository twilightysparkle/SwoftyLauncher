//! A token search's text: `key:value` qualifiers, a value with spaces in quotes, the free text around them, what is
//! being typed at the cursor, and how well a suggestion matches what is typed.

use std::ops::Range;

/// A qualifier key a token search knows, with the other spellings it takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Key {
    pub(crate) name: &'static str,
    pub(crate) aliases: &'static [&'static str],
}

/// One `key:value` qualifier.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Token {
    pub(crate) key: String,
    pub(crate) value: String,
}

impl Token {
    pub(crate) fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
        }
    }

    /// The qualifier as it is typed: `key:value`, the value quoted when it needs to be.
    pub(crate) fn text(&self) -> String {
        format!("{}:{}", self.key, quote(&self.value))
    }
}

/// A search's qualifiers in the order typed, and its free text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Parsed {
    pub(crate) tokens: Vec<Token>,
    pub(crate) text: String,
}

/// What is being typed at the cursor, which the dropdown suggests for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Typing {
    /// Nothing: the cursor is at the start or after a space.
    Nothing,
    /// A word that may become a key or name a value of any key.
    Word(String),
    /// A value, maybe still empty, after a known key.
    Value { key: &'static str, value: String },
}

/// `value` as a qualifier writes it: in quotes when it is empty or holds whitespace. A quote inside a value can't be
/// written, so it is left out.
pub(crate) fn quote(value: &str) -> String {
    let value = value.replace('"', "");
    if !value.is_empty() && !value.chars().any(char::is_whitespace) {
        value
    } else {
        format!("\"{value}\"")
    }
}

fn unquote(value: &str) -> &str {
    let value = value.strip_prefix('"').unwrap_or(value);
    value.strip_suffix('"').unwrap_or(value)
}

/// The byte ranges of `text`'s words: runs split by whitespace outside quotes.
fn words(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = None;
    let mut quoted = false;
    for (i, c) in text.char_indices() {
        if c == '"' {
            quoted = !quoted;
        }
        if c.is_whitespace() && !quoted {
            if let Some(s) = start.take() {
                out.push(s..i);
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        out.push(s..text.len());
    }
    out
}

fn canonical(key: &str, keys: &[Key]) -> Option<&'static str> {
    let key = key.to_lowercase();
    keys.iter()
        .find(|k| k.name == key || k.aliases.contains(&key.as_str()))
        .map(|k| k.name)
}

/// Whether `key` is one of `keys` or another spelling of one.
pub(crate) fn known(key: &str, keys: &[Key]) -> bool {
    canonical(key, keys).is_some()
}

/// `word` as a qualifier of one of `keys`: the key's name and the value, unquoted.
fn qualifier<'a>(word: &'a str, keys: &[Key]) -> Option<(&'static str, &'a str)> {
    let (key, value) = word.split_once(':')?;
    Some((canonical(key, keys)?, unquote(value)))
}

/// Reads `text`: each word that is a known key with a value becomes a qualifier, the rest is the free text, its
/// words joined by single spaces.
pub(crate) fn parse(text: &str, keys: &[Key]) -> Parsed {
    let mut out = Parsed::default();
    let mut free = Vec::new();
    for r in words(text) {
        let word = &text[r];
        match qualifier(word, keys) {
            Some((key, value)) if !value.trim().is_empty() => out.tokens.push(Token::new(key, value.trim())),
            _ => free.push(word),
        }
    }
    out.text = free.join(" ");
    out
}

/// Writes `parsed` back as text: the qualifiers, then the free text.
pub(crate) fn format(parsed: &Parsed) -> String {
    parsed
        .tokens
        .iter()
        .map(Token::text)
        .chain((!parsed.text.is_empty()).then(|| parsed.text.clone()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// What is typed at byte `cursor` of `text`, and the bytes it covers, which a pick replaces.
pub(crate) fn typing(text: &str, cursor: usize, keys: &[Key]) -> (Range<usize>, Typing) {
    let cursor = cursor.min(text.len());
    let Some(r) = words(text)
        .into_iter()
        .find(|r| r.start < cursor && cursor <= r.end)
    else {
        return (cursor..cursor, Typing::Nothing);
    };
    let word = &text[r.clone()];
    let what = match qualifier(word, keys) {
        Some((key, value)) => Typing::Value {
            key,
            value: value.to_owned(),
        },
        None => Typing::Word(word.to_owned()),
    };
    (r, what)
}

/// `text` with the bytes `range` replaced by `with`, its words joined by single spaces.
pub(crate) fn replaced(text: &str, range: Range<usize>, with: &str) -> String {
    let start = range.start.min(text.len());
    let end = range.end.clamp(start, text.len());
    let joined = format!("{} {with} {}", &text[..start], &text[end..]);
    let words: Vec<&str> = words(&joined).into_iter().map(|r| &joined[r]).collect();
    words.join(" ")
}

fn word_starts(text: &str) -> impl Iterator<Item = usize> + '_ {
    text.char_indices()
        .filter(|&(i, c)| {
            c.is_alphanumeric() && text[..i].chars().next_back().is_none_or(|p| !p.is_alphanumeric())
        })
        .map(|(i, _)| i)
}

/// How well `typed` matches `label`, ignoring case: 3 when the label starts with it, 2 when one of its words does, 1
/// when it is inside it, with the bytes of `label` it covers. Nothing typed matches everything, with 0.
pub(crate) fn matches(typed: &str, label: &str) -> Option<(u8, Range<usize>)> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        return Some((0, 0..0));
    }
    let lower = label.to_lowercase();
    let mark = |at: usize| {
        if lower.len() == label.len() {
            at..at + typed.len()
        } else {
            0..0
        }
    };
    if lower.starts_with(&typed) {
        return Some((3, mark(0)));
    }
    if let Some(at) = word_starts(&lower).find(|&i| lower[i..].starts_with(&typed)) {
        return Some((2, mark(at)));
    }
    lower.find(&typed).map(|at| (1, mark(at)))
}

/// The candidates, each a label and a count, that `typed` matches: best match first, then the higher count, then the
/// label; at most `limit` of them, as each one's index and the bytes of its label that match.
pub(crate) fn rank<'a>(
    typed: &str,
    candidates: impl IntoIterator<Item = (&'a str, usize)>,
    limit: usize,
) -> Vec<(usize, Range<usize>)> {
    let mut found: Vec<(usize, u8, Range<usize>, usize, String)> = candidates
        .into_iter()
        .enumerate()
        .filter_map(|(i, (label, count))| {
            matches(typed, label).map(|(score, mark)| (i, score, mark, count, label.to_lowercase()))
        })
        .collect();
    found.sort_by(|a, b| b.1.cmp(&a.1).then(b.3.cmp(&a.3)).then_with(|| a.4.cmp(&b.4)));
    found
        .into_iter()
        .take(limit)
        .map(|(i, _, mark, _, _)| (i, mark))
        .collect()
}
