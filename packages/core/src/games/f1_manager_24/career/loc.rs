//! The game's localisation expressions, the form every text of the career database takes: `[KEY]`, or
//! `[KEY:Param=Value:...]` where a value is another expression, `{number}`, `(number)` or `|literal text|`. The game
//! resolves them itself; the editor reads them as near-enough plain text and writes text as literals. Once the
//! launcher has read the player's copy of the game with [`load_game_text`], the inbox reads keys as the game's own
//! English text with [`plain_in`].

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, RwLock};

use swofty_formats::unreal::locres::{LocMeta, LocRes};

use super::super::build::stock::{Paks, Stock};
use super::super::tracks::strings::TARGET;
use super::names;
use crate::Result;

static GAME_TEXT: RwLock<Option<Arc<HashMap<String, String>>>> = RwLock::new(None);

/// Reads the English text of the game in `game_dir`, its native `Volta.locres`, where the inbox's keys live, and
/// keeps it for [`game_text`]. Returns how many texts it read; on an error what was kept before stays.
pub fn load_game_text(game_dir: &Path) -> Result<usize> {
    let stock = Paks::new(game_dir);
    let meta = LocMeta::parse(&stock.file(&format!("{TARGET}/Volta.locmeta"))?)?;
    let texts = texts_of(&stock.file(&format!("{TARGET}/{}", meta.native_locres))?)?;
    let read = texts.len();
    *GAME_TEXT.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(texts));
    Ok(read)
}

/// A `.locres`'s texts by key, the first of a key that several namespaces share.
pub fn texts_of(locres: &[u8]) -> Result<HashMap<String, String>> {
    let res = LocRes::parse(locres)?;
    let mut texts = HashMap::with_capacity(res.entries.len());
    for e in res.entries {
        texts.entry(e.key).or_insert(e.text);
    }
    Ok(texts)
}

/// The game's English text [`load_game_text`] kept, if it has read any.
pub fn game_text() -> Option<Arc<HashMap<String, String>>> {
    GAME_TEXT.read().ok()?.clone()
}

/// The game's `text` with its `{Param}`s filled from `params`, without rich-text tags; None when it uses a value the
/// expression lacks, a form the editor can't fill, such as `{Gender}|gender(his,her)`, or comes out empty.
fn filled(text: &str, params: &[(String, Expr)], game: &HashMap<String, String>) -> Option<String> {
    if text.contains("}|") {
        return None;
    }
    let mut out = text.to_owned();
    for (k, v) in params {
        out = out.replace(&format!("{{{k}}}"), &render(v, Some(game)));
    }
    if out.contains('{') {
        return None;
    }
    let mut plain = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while let Some(at) = rest.find('<') {
        plain.push_str(&rest[..at]);
        match rest[at..].find('>') {
            Some(end)
                if rest[at + 1..at + end]
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '/' || c == '_') =>
            {
                rest = &rest[at + end + 1..];
            }
            _ => {
                plain.push('<');
                rest = &rest[at + 1..];
            }
        }
    }
    plain.push_str(rest);
    (!plain.trim().is_empty()).then_some(plain)
}

/// One parsed expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Key(String, Vec<(String, Expr)>),
    Literal(String),
    Number(String),
    Text(String),
}

/// Parses `text` as an expression; text that isn't one comes back as [`Expr::Text`].
pub fn parse(text: &str) -> Expr {
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    match value(&chars, &mut at) {
        Some(e) if at == chars.len() => e,
        _ => Expr::Text(text.to_owned()),
    }
}

/// Whether `text` is a whole expression the game can resolve, such as `[TeamName_F1_McLaren]`.
pub fn is_expr(text: &str) -> bool {
    text.starts_with('[') && matches!(parse(text), Expr::Key(..))
}

fn value(chars: &[char], at: &mut usize) -> Option<Expr> {
    match chars.get(*at)? {
        '[' => key(chars, at),
        '|' => enclosed(chars, at, '|').map(Expr::Literal),
        '{' => enclosed(chars, at, '}').map(Expr::Number),
        '(' => enclosed(chars, at, ')').map(Expr::Number),
        _ => {
            let start = *at;
            while *at < chars.len() && !matches!(chars[*at], ':' | ']') {
                *at += 1;
            }
            Some(Expr::Text(chars[start..*at].iter().collect()))
        }
    }
}

fn enclosed(chars: &[char], at: &mut usize, close: char) -> Option<String> {
    let start = *at + 1;
    let end = start + chars.get(start..)?.iter().position(|c| *c == close)?;
    *at = end + 1;
    Some(chars[start..end].iter().collect())
}

fn key(chars: &[char], at: &mut usize) -> Option<Expr> {
    *at += 1;
    let start = *at;
    while *at < chars.len() && !matches!(chars[*at], ':' | ']' | '[' | '|') {
        *at += 1;
    }
    let name: String = chars[start..*at].iter().collect();
    if name.is_empty() {
        return None;
    }
    let mut params = Vec::new();
    loop {
        match chars.get(*at)? {
            ']' => {
                *at += 1;
                return Some(Expr::Key(name, params));
            }
            ':' => {
                *at += 1;
                let p = *at;
                while *at < chars.len() && chars[*at] != '=' && chars[*at] != ']' {
                    *at += 1;
                }
                if chars.get(*at) != Some(&'=') {
                    return None;
                }
                let param: String = chars[p..*at].iter().collect();
                *at += 1;
                params.push((param, value(chars, at)?));
            }
            _ => return None,
        }
    }
}

/// `text` as the game shows it, as near as the editor can without the game's string tables: literals as their
/// text, people's names as names, team names spaced, other keys as their words with their values.
pub fn plain(text: &str) -> String {
    render(&parse(text), None)
}

/// [`plain`], with the keys `game` has as the game's own text; a key it lacks, or a text whose values it can't
/// fill, reads as [`plain`] reads it.
pub fn plain_in(text: &str, game: Option<&HashMap<String, String>>) -> String {
    render(&parse(text), game)
}

fn render(e: &Expr, game: Option<&HashMap<String, String>>) -> String {
    match e {
        Expr::Literal(t) | Expr::Number(t) | Expr::Text(t) => t.clone(),
        Expr::Key(name, params) => {
            let param = |p: &str| params.iter().find(|(k, _)| k == p).map(|(_, v)| render(v, game));
            if name == "STRING_LITERAL" {
                return param("Value").unwrap_or_default();
            }
            if let Some(text) = game.and_then(|g| filled(g.get(name)?, params, g)) {
                return text;
            }
            if name.starts_with("StaffName_FullName") {
                let parts: Vec<String> = ["Forename", "Surname"].iter().filter_map(|p| param(p)).collect();
                return parts.join(" ");
            }
            if name.starts_with("StaffName_") || name.starts_with("DriverCode_") {
                return names::pretty(&format!("[{name}]"));
            }
            if let Some(team) = name
                .strip_prefix("TeamName_")
                .map(|t| t.split_once('_').map_or(t, |(_, rest)| rest))
            {
                return names::spaced(team);
            }
            let words = words(name);
            let values: Vec<String> = params
                .iter()
                .filter(|(k, _)| !k.ends_with("Gender"))
                .map(|(_, v)| render(v, game))
                .filter(|v| !v.trim().is_empty())
                .collect();
            match values.is_empty() {
                true => words,
                false => format!("{words}: {}", values.join(", ")),
            }
        }
    }
}

/// `MAIL_RACE_PREP_SUBJECT` as `Mail race prep subject`.
fn words(key: &str) -> String {
    let spaced = names::spaced(key).replace('_', " ");
    let lower = spaced.to_lowercase();
    let mut chars = lower.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Text in a literal: `[STRING_LITERAL:Value=|text|]`, or None when the text has a `|`, `[` or `]`, which a literal
/// can't hold.
pub fn literal(text: &str) -> Option<String> {
    (!text.contains(['|', '[', ']'])).then(|| names::literal(text))
}

/// `text` safe inside the game's HTML: `&`, `<` and `>` as entities.
pub fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// A body text as the game's mail HTML: paragraphs split on blank lines, line breaks inside them kept. One line comes
/// back as it is.
pub fn paragraphs(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let paras: Vec<String> = text
        .split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| {
            p.lines()
                .map(|l| escape_html(l.trim()))
                .collect::<Vec<_>>()
                .join("<br>")
        })
        .collect();
    match paras.as_slice() {
        [one] if !one.contains("<br>") => one.clone(),
        _ => paras.iter().map(|p| format!("<p>{p}</p>")).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expressions_parse_with_nested_values() {
        let e = parse("[MAIL_RACE_PREP_SUBJECT:TrackName=[RACE_NAME_19]]");
        assert_eq!(
            e,
            Expr::Key(
                "MAIL_RACE_PREP_SUBJECT".into(),
                vec![("TrackName".into(), Expr::Key("RACE_NAME_19".into(), vec![]))]
            )
        );
        assert!(is_expr("[TeamName_F1_McLaren]"));
        assert!(is_expr("[PERCENTAGE:Value={75.0}]"));
        assert!(!is_expr("[unclosed"));
        assert!(!is_expr("plain text"));
        assert!(!is_expr("[a] and [b]"));
    }

    #[test]
    fn expressions_read_as_plain_text() {
        assert_eq!(plain("[STRING_LITERAL:Value=|Hello there|]"), "Hello there");
        assert_eq!(
            plain(
                "[StaffName_FullName:Forename=[StaffName_Forename_Male_Lando]:Surname=[StaffName_Surname_Norris]]"
            ),
            "Lando Norris"
        );
        assert_eq!(plain("[TeamName_F1_RedBullRacing]"), "Red Bull Racing");
        assert_eq!(
            plain("[MAIL_WELCOME_TO_SEASON:Year=|2024|]"),
            "Mail welcome to season: 2024"
        );
        assert_eq!(
            plain(
                "[MAIL_DRIVER_CONTRACT_RENEWAL:StaffName=[StaffName_FullName:Forename=[STRING_LITERAL:Value=|Swofty|]:Surname=[StaffName_Surname_Launcher]]:Gender={0}]"
            ),
            "Mail driver contract renewal: Swofty Launcher"
        );
        assert_eq!(plain("not a key"), "not a key");
    }

    #[test]
    fn keys_read_as_the_games_own_text_where_it_has_them() {
        let game = HashMap::from([
            ("SWOFTY_LOC_TEST_SUBJECT".to_owned(), "First Day".to_owned()),
            (
                "SWOFTY_LOC_TEST_SIGNED".to_owned(),
                "<Bold>{Team}</> sign {Driver}".to_owned(),
            ),
            ("SWOFTY_LOC_TEST_TEAM".to_owned(), "Oracle Red Bull".to_owned()),
            (
                "SWOFTY_LOC_TEST_GENDER".to_owned(),
                "{Who} renews {Gender}|gender(his,her) deal".to_owned(),
            ),
            ("SWOFTY_LOC_TEST_EMPTY".to_owned(), " ".to_owned()),
        ]);
        let g = Some(&game);
        assert_eq!(plain_in("[SWOFTY_LOC_TEST_SUBJECT]", g), "First Day");
        assert_eq!(
            plain_in(
                "[SWOFTY_LOC_TEST_SIGNED:Team=[SWOFTY_LOC_TEST_TEAM]:Driver=|Swofty|]",
                g
            ),
            "Oracle Red Bull sign Swofty"
        );
        for raw in [
            "[SWOFTY_LOC_TEST_SIGNED:Team=|Haas|]",
            "[SWOFTY_LOC_TEST_GENDER:Who=|Lando|:Gender={0}]",
            "[SWOFTY_LOC_TEST_EMPTY]",
            "[MAIL_WELCOME_TO_SEASON:Year=|2024|]",
            "[TeamName_F1_RedBullRacing]",
            "[STRING_LITERAL:Value=|Hello there|]",
            "plain text",
        ] {
            assert_eq!(plain_in(raw, g), plain(raw), "{raw}");
            assert_eq!(plain_in(raw, None), plain(raw), "{raw}");
        }
        assert_eq!(
            plain_in("[SWOFTY_LOC_TEST_SUBJECT]", None),
            "Swofty loc test subject"
        );
        assert_eq!(filled("a <b and c", &[], &game).as_deref(), Some("a <b and c"));
        assert!(load_game_text(Path::new("/no/such/game")).is_err());
    }

    #[test]
    fn the_games_own_locres_names_the_first_mail_as_the_game_does() {
        let Some(file) = std::env::var_os("SWOFTY_F1M_LOCRES") else {
            return;
        };
        let game = texts_of(&std::fs::read(file).expect("the stock Volta.locres")).expect("a locres");
        assert!(game.len() > 1000, "{} texts", game.len());
        assert_eq!(plain_in("[Mail_WelcomeToF1_Subject]", Some(&game)), "First Day");
        assert_eq!(plain("[Mail_WelcomeToF1_Subject]"), "Mail welcome to f1 subject");
    }

    #[test]
    fn text_goes_in_literals_and_html_paragraphs() {
        assert_eq!(
            literal("Big news").as_deref(),
            Some("[STRING_LITERAL:Value=|Big news|]")
        );
        assert_eq!(literal("a | b"), None);
        assert_eq!(literal("[x]"), None);
        assert_eq!(paragraphs("One line"), "One line");
        assert_eq!(
            paragraphs("First.\n\nSecond, & more."),
            "<p>First.</p><p>Second, &amp; more.</p>"
        );
        assert_eq!(paragraphs("a\nb"), "<p>a<br>b</p>");
        assert_eq!(paragraphs("x < y"), "x &lt; y");
    }
}
