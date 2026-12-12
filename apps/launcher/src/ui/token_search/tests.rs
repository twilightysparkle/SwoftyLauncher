use super::query::*;

const KEYS: &[Key] = &[
    Key {
        name: "author",
        aliases: &["by"],
    },
    Key {
        name: "category",
        aliases: &["cat"],
    },
    Key {
        name: "is",
        aliases: &[],
    },
];

fn tokens(parsed: &Parsed) -> Vec<(&str, &str)> {
    parsed
        .tokens
        .iter()
        .map(|t| (t.key.as_str(), t.value.as_str()))
        .collect()
}

#[test]
fn reads_qualifiers_and_free_text() {
    let p = parse("author:kizi monaco  is:installed 1990", KEYS);
    assert_eq!(tokens(&p), [("author", "kizi"), ("is", "installed")]);
    assert_eq!(p.text, "monaco 1990");
}

#[test]
fn reads_quoted_values_with_spaces() {
    let p = parse("author:\"Sim Dream\" tracks", KEYS);
    assert_eq!(tokens(&p), [("author", "Sim Dream")]);
    assert_eq!(p.text, "tracks");
    let open = parse("author:\"Sim Dr", KEYS);
    assert_eq!(tokens(&open), [("author", "Sim Dr")]);
}

#[test]
fn takes_aliases_and_any_case_and_leaves_the_rest_as_text() {
    let p = parse("BY:kizi Cat:tracks foo:bar author: is:\"\"", KEYS);
    assert_eq!(tokens(&p), [("author", "kizi"), ("category", "tracks")]);
    assert_eq!(p.text, "foo:bar author: is:\"\"");
}

#[test]
fn quotes_only_the_values_that_need_it() {
    assert_eq!(quote("kizi"), "kizi");
    assert_eq!(quote("Sim Dream"), "\"Sim Dream\"");
    assert_eq!(quote(""), "\"\"");
    assert_eq!(quote("say \"hi\""), "\"say hi\"");
    assert_eq!(Token::new("author", "Sim Dream").text(), "author:\"Sim Dream\"");
}

#[test]
fn round_trips_text_and_chips() {
    for text in [
        "author:kizi",
        "author:\"Sim Dream\" category:tracks monaco",
        "is:installed is:starred free text here",
        "plain words only",
        "",
    ] {
        assert_eq!(format(&parse(text, KEYS)), text);
    }
    let parsed = Parsed {
        tokens: vec![
            Token::new("author", "Twilighty Sparkle"),
            Token::new("category", "tracks"),
            Token::new("is", "updates"),
        ],
        text: "classic helmets".into(),
    };
    assert_eq!(parse(&format(&parsed), KEYS), parsed);
}

#[test]
fn finds_what_is_typed_at_the_cursor() {
    assert_eq!(typing("", 0, KEYS), (0..0, Typing::Nothing));
    assert_eq!(typing("monaco ", 7, KEYS), (7..7, Typing::Nothing));
    assert_eq!(typing("aut", 3, KEYS), (0..3, Typing::Word("aut".into())));
    assert_eq!(
        typing("monaco author:ki", 16, KEYS),
        (
            7..16,
            Typing::Value {
                key: "author",
                value: "ki".into()
            }
        )
    );
    assert_eq!(
        typing("by:", 3, KEYS),
        (
            0..3,
            Typing::Value {
                key: "author",
                value: String::new()
            }
        )
    );
    assert_eq!(
        typing("author:\"Sim Dr", 14, KEYS),
        (
            0..14,
            Typing::Value {
                key: "author",
                value: "Sim Dr".into()
            }
        )
    );
    assert_eq!(typing("foo:ba", 6, KEYS), (0..6, Typing::Word("foo:ba".into())));
    assert_eq!(
        typing("monaco tracks", 3, KEYS),
        (0..6, Typing::Word("monaco".into()))
    );
}

#[test]
fn replaces_what_is_typed_and_tidies_the_spaces() {
    assert_eq!(replaced("monaco author:ki", 7..16, ""), "monaco");
    assert_eq!(replaced("aut", 0..3, "author:"), "author:");
    assert_eq!(replaced("one  aut two", 5..8, ""), "one two");
    assert_eq!(replaced("x", 5..9, ""), "x");
}

#[test]
fn matches_starts_then_words_then_insides() {
    assert_eq!(matches("kiz", "Kizikafuka"), Some((3, 0..3)));
    assert_eq!(matches("dream", "Sim Dream"), Some((2, 4..9)));
    assert_eq!(matches("afu", "Kizikafuka"), Some((1, 5..8)));
    assert_eq!(matches("", "Anything"), Some((0, 0..0)));
    assert_eq!(matches("zzz", "Kizikafuka"), None);
}

#[test]
fn ranks_suggestions_by_match_then_count_then_name() {
    let authors = [
        ("Sim Dream", 4),
        ("Simon", 2),
        ("Kizikafuka", 10),
        ("Asim", 7),
        ("Simba", 9),
    ];
    let ranked: Vec<&str> = rank("sim", authors, 10)
        .into_iter()
        .map(|(i, _)| authors[i].0)
        .collect();
    assert_eq!(ranked, ["Simba", "Sim Dream", "Simon", "Asim"]);
    let everyone: Vec<&str> = rank("", authors, 3)
        .into_iter()
        .map(|(i, _)| authors[i].0)
        .collect();
    assert_eq!(everyone, ["Kizikafuka", "Simba", "Asim"]);
    let marks: Vec<_> = rank("dream", authors, 5).into_iter().map(|(_, m)| m).collect();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0], 4..9);
}
