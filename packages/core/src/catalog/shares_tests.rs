use super::*;
use serde_json::json;

const CORE: &str = CORE_ID;

fn profile(addons: &[(&str, bool)]) -> Profile {
    let mut p = Profile::new("mine");
    for (id, on) in addons {
        p.set_enabled(id, *on).unwrap();
    }
    p
}

fn builtin(id: &str) -> bool {
    id == "swofty.hud" || id == CORE
}

fn ids(p: &Profile) -> Vec<(&str, bool)> {
    p.addons.iter().map(|a| (a.id.as_str(), a.enabled)).collect()
}

fn shared(addons: Value, options: Value, shader: Value) -> Shared {
    serde_json::from_value(json!({
        "code": "k3Jd9xQa",
        "url": "https://launcher.swofty.net/p/?k3Jd9xQa",
        "game": "f1_25",
        "title": "Swofty's setup",
        "owner": {"id": "1", "name": "swofty", "avatar": null},
        "installs": 3,
        "addons": addons,
        "options": options,
        "shader": shader,
    }))
    .unwrap()
}

#[test]
fn a_snapshot_holds_the_browser_addons_that_are_on_in_order_with_their_settings_and_every_builtin() {
    let mut p = profile(&[
        ("s.2011", true),
        ("swofty.hud", false),
        ("my.local", true),
        ("demo.off", false),
        ("demo.shader", true),
        (crate::updates::managed::ID, true),
    ]);
    p.options
        .insert("s.2011".into(), BTreeMap::from([("laps".into(), json!(12))]));
    p.options
        .insert("demo.off".into(), BTreeMap::from([("x".into(), json!(1))]));
    p.options
        .insert("my.local".into(), BTreeMap::from([("y".into(), json!(2))]));
    p.options
        .insert("swofty.hud".into(), BTreeMap::from([("fov".into(), json!(80))]));
    p.options.insert("demo.shader".into(), BTreeMap::new());
    p.shader = Some("addon:demo.shader/sharp".into());
    let listed = |id: &str| matches!(id, "s.2011" | "demo.off" | "demo.shader");
    let version = |id: &str| (id == "s.2011").then(|| "1.2.0".to_owned());
    let (s, left_out) = snapshot(
        &p,
        "f1_25",
        "  My   career\tsetup ",
        builtin,
        listed,
        version,
        |_| None,
    );

    assert_eq!(left_out, vec!["my.local".to_owned()]);
    assert_eq!(s.game, "f1_25");
    assert_eq!(s.title, "My career setup");
    let got: Vec<(&str, bool, bool, Option<&str>)> = s
        .addons
        .iter()
        .map(|e| (e.id.as_str(), e.builtin, e.on, e.version.as_deref()))
        .collect();
    assert_eq!(
        got,
        vec![
            (CORE, true, true, None),
            ("s.2011", false, true, Some("1.2.0")),
            ("swofty.hud", true, false, None),
            ("demo.shader", false, true, None),
        ]
    );
    assert_eq!(
        serde_json::to_value(&s.options).unwrap(),
        json!({"s.2011": {"laps": 12}, "swofty.hud": {"fov": 80}})
    );
    assert_eq!(s.shader.as_deref(), Some("addon:demo.shader/sharp"));
    assert!(worth_sharing(&s));

    let body = serde_json::to_value(&s).unwrap();
    assert_eq!(
        body["addons"][0],
        json!({"id": CORE, "builtin": true, "on": true})
    );
    assert_eq!(
        body["addons"][1],
        json!({"id": "s.2011", "on": true, "version": "1.2.0"})
    );
}

#[test]
fn a_personal_shader_or_one_of_an_addon_left_out_is_not_shared() {
    let mut p = profile(&[("my.local", true)]);
    p.shader = Some("personal:mine".into());
    let (s, _) = snapshot(&p, "f1_25", "x", builtin, |_| false, |_| None, |_| None);
    assert_eq!(s.shader, None);
    assert!(!worth_sharing(&s));
    p.shader = Some("addon:my.local/sharp".into());
    assert_eq!(
        snapshot(&p, "f1_25", "x", builtin, |_| false, |_| None, |_| None)
            .0
            .shader,
        None
    );
}

#[test]
fn applying_a_share_puts_its_addons_first_in_order_and_turns_the_rest_off() {
    let mut p = profile(&[
        ("mine.a", true),
        ("s.2011", false),
        ("swofty.hud", true),
        ("mine.b", false),
    ]);
    p.options
        .insert("mine.a".into(), BTreeMap::from([("keep".into(), json!(true))]));
    p.options
        .insert("s.2011".into(), BTreeMap::from([("laps".into(), json!(3))]));
    p.shader = Some("personal:mine".into());
    let s = shared(
        json!([
            {"id": CORE, "builtin": true, "on": true},
            {"id": "s.2011", "on": true, "listed": true, "name": "Season 2011", "size": 10},
            {"id": "swofty.hud", "builtin": true, "on": false},
            {"id": "swofty.newer", "builtin": true, "on": true},
            {"id": "demo.gone", "on": true, "listed": false},
            {"id": "demo.shader", "on": true, "listed": true},
            {"id": "Bad Id", "on": true, "listed": true},
        ]),
        json!({"s.2011": {"laps": 12}, "swofty.hud": {"fov": 80}, "demo.gone": {"x": 1}}),
        json!("addon:demo.shader/sharp"),
    );
    apply(&mut p, &s, builtin, |_| false, |_| None);

    assert_eq!(
        ids(&p),
        vec![
            (CORE, true),
            ("s.2011", true),
            ("swofty.hud", false),
            ("demo.shader", true),
            ("mine.a", false),
            ("mine.b", false),
        ]
    );
    assert_eq!(
        serde_json::to_value(&p.options).unwrap(),
        json!({"mine.a": {"keep": true}, "s.2011": {"laps": 12}, "swofty.hud": {"fov": 80}})
    );
    assert_eq!(p.shader.as_deref(), Some("addon:demo.shader/sharp"));
    assert_eq!(
        p.share,
        Some(ShareLink {
            code: "k3Jd9xQa".into(),
            mine: false,
            title: "Swofty's setup".into(),
        })
    );
    let saved = serde_json::to_value(&p).unwrap();
    assert_eq!(
        saved["share"],
        json!({"code": "k3Jd9xQa", "title": "Swofty's setup"})
    );
    let back: Profile = serde_json::from_value(saved).unwrap();
    assert_eq!(back.share, p.share);
}

#[test]
fn applying_it_again_takes_the_new_order_and_drops_settings_the_share_no_longer_has() {
    let first = shared(
        json!([{"id": "a.one", "listed": true}, {"id": "a.two", "listed": true}]),
        json!({"a.one": {"x": 1}, "a.two": {"y": 2}}),
        json!("addon:a.two/look"),
    );
    let mut p = profile(&[]);
    apply(&mut p, &first, builtin, |_| false, |_| None);
    assert_eq!(ids(&p), vec![(CORE, true), ("a.one", true), ("a.two", true)]);

    let second = shared(
        json!([{"id": "a.two", "listed": true}, {"id": "a.three", "listed": true}]),
        json!({"a.two": {"y": 5}}),
        Value::Null,
    );
    apply(&mut p, &second, builtin, |_| false, |_| None);
    assert_eq!(
        ids(&p),
        vec![(CORE, true), ("a.two", true), ("a.three", true), ("a.one", false)]
    );
    assert_eq!(
        serde_json::to_value(&p.options).unwrap(),
        json!({"a.one": {"x": 1}, "a.two": {"y": 5}})
    );
    assert_eq!(p.shader, None);
}

#[test]
fn an_addon_the_browser_stopped_listing_goes_in_only_when_it_is_installed() {
    let s = shared(
        json!([{"id": "demo.gone", "listed": false}]),
        json!({}),
        Value::Null,
    );
    let mut p = profile(&[]);
    apply(&mut p, &s, builtin, |id| id == "demo.gone", |_| None);
    assert_eq!(ids(&p), vec![(CORE, true), ("demo.gone", true)]);
}

fn spec() -> Vec<AddonOption> {
    serde_json::from_value(json!([
        {"id": "laps", "type": "slider", "default": 10, "min": 1, "max": 50, "binds": "native"},
        {"id": "assists", "type": "toggle", "default": false, "binds": "native"},
        {"id": "level", "type": "choice", "default": "easy", "values": ["easy", "hard"], "binds": "native"},
        {"id": "nickname", "type": "text", "default": "", "binds": "native"},
        {"id": "api_key", "type": "text", "default": "", "binds": "native"},
        {"id": "room", "type": "text", "default": "", "hidden": true, "binds": "native"},
        {"id": "muted", "type": "toggle", "default": false, "hidden": true, "binds": "native"},
    ]))
    .unwrap()
}

#[test]
fn only_declared_plain_settings_that_are_not_secrets_are_shared_or_taken() {
    let spec = spec();
    let declared = |id: &str| (id == "a.one").then_some(spec.as_slice());
    let values = json!({
        "laps": 12,
        "assists": "yes",
        "level": "hard",
        "nickname": "Swofty",
        "api_key": "abc",
        "undeclared": 1,
        "session_token": 5,
        "room": "192.168.1.20:7777",
        "muted": true,
    });
    let mut p = profile(&[("a.one", true), ("a.two", true)]);
    p.options
        .insert("a.one".into(), serde_json::from_value(values.clone()).unwrap());
    p.options.insert(
        "a.two".into(),
        serde_json::from_value(
            json!({"long": "x".repeat(TEXT_MAX + 1), "list": [1], "fine": 2.5, "auth": true}),
        )
        .unwrap(),
    );
    let (s, _) = snapshot(&p, "f1_25", "x", builtin, |_| true, |_| None, declared);
    assert_eq!(
        serde_json::to_value(&s.options).unwrap(),
        json!({"a.one": {"laps": 12, "level": "hard", "nickname": "Swofty"}, "a.two": {"fine": 2.5}})
    );

    let foreign = shared(
        json!([{"id": "a.one", "listed": true}, {"id": "a.two", "listed": true}]),
        json!({"a.one": values, "a.two": {"level": "anything", "cookie": 1, "nested": {"x": 1}}}),
        Value::Null,
    );
    let mut p = profile(&[]);
    apply(&mut p, &foreign, builtin, |_| false, declared);
    assert_eq!(
        serde_json::to_value(&p.options).unwrap(),
        json!({"a.one": {"laps": 12, "level": "hard", "nickname": "Swofty"}, "a.two": {"level": "anything"}})
    );

    let mut p = profile(&[("a.one", true)]);
    p.options.insert(
        "a.one".into(),
        serde_json::from_value(
            json!({"laps": 3, "level": "easy", "api_key": "mine", "room": "10.0.0.2:7777", "chat_seen": 41}),
        )
        .unwrap(),
    );
    let update = shared(
        json!([{"id": "a.one", "listed": true}]),
        json!({"a.one": {"laps": 20, "room": "203.0.113.9:1", "api_key": "theirs", "chat_seen": 1}}),
        Value::Null,
    );
    apply(&mut p, &update, builtin, |_| false, declared);
    assert_eq!(
        serde_json::to_value(&p.options).unwrap(),
        json!({"a.one": {"laps": 20, "api_key": "mine", "room": "10.0.0.2:7777", "chat_seen": 41}})
    );
    assert!(!shareable("level", &json!("medium"), Some(&spec)));
    assert!(!shareable("laps", &json!(true), Some(&spec)));
    assert!(!shareable("room", &json!("192.168.1.20:7777"), Some(&spec)));
    assert!(!shareable("muted", &json!(true), Some(&spec)));
    assert!(!shareable("nickname", &json!("C:\\Users\\jo\\x"), Some(&spec)));
    assert!(!shareable("anything", &json!("/home/jo"), None));
}

#[test]
fn a_shared_title_becomes_a_free_profile_name() {
    let none = |_: &str| false;
    assert_eq!(
        profile_name("Swofty's Career Setup!", none),
        "Swofty-s-Career-Setup"
    );
    assert_eq!(profile_name("  2011 / real names ", none), "2011-real-names");
    assert_eq!(profile_name("日本語", none), "shared");
    assert_eq!(profile_name("vanilla", none), "shared");
    let taken = |n: &str| n == "grid" || n == "grid-2";
    assert_eq!(profile_name("grid", taken), "grid-3");
    let long = profile_name(&"a".repeat(80), none);
    assert_eq!(long.len(), 32);
    for title in ["Swofty's Career Setup!", "-lead", "a_b c", &"word ".repeat(20)] {
        assert!(
            crate::profile::valid_new_name(&profile_name(title, none)),
            "{title}"
        );
    }
}

#[test]
fn links_open_a_shared_profile_or_an_addon_and_nothing_else() {
    assert_eq!(
        page_of_link("swofty://profile/k3Jd9xQa").as_deref(),
        Some("share:k3Jd9xQa")
    );
    assert_eq!(
        page_of_link("SWOFTY://profile/k3Jd9xQa/").as_deref(),
        Some("share:k3Jd9xQa")
    );
    assert_eq!(
        page_of_link("swofty://p/k3Jd9xQa?from=web").as_deref(),
        Some("share:k3Jd9xQa")
    );
    assert_eq!(
        page_of_link("swofty:profile/k3Jd9xQa").as_deref(),
        Some("share:k3Jd9xQa")
    );
    assert_eq!(
        page_of_link("swofty://addon/swofty.seasons-2011").as_deref(),
        Some("addon:swofty.seasons-2011")
    );
    assert_eq!(
        page_of_link("swofty://addon/demo.kitchen?game=overcooked_2").as_deref(),
        Some("game-addon:overcooked_2:demo.kitchen")
    );
    assert_eq!(
        page_of_link("swofty://addon/demo.kitchen/?from=web&game=f1_25#top").as_deref(),
        Some("game-addon:f1_25:demo.kitchen")
    );
    assert_eq!(
        page_of_link("swofty://addon/demo.kitchen?game=gta_6").as_deref(),
        Some("addon:demo.kitchen")
    );
    for bad in [
        "swofty://profile/short",
        "swofty://profile/k3Jd9xQ0",
        "swofty://profile/k3Jd9xQa/extra",
        "swofty://addon/Bad.Id",
        "swofty://addon/x",
        "swofty://addon/a\" --open=login",
        "swofty://settings/k3Jd9xQa",
        "https://launcher.swofty.net/p/?k3Jd9xQa",
        "swofty-launcher://profile/k3Jd9xQa",
        "",
    ] {
        assert_eq!(page_of_link(bad), None, "{bad}");
    }
    let args = |a: &[&str]| a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        link_arg(args(&["--minimized", "swofty://profile/k3Jd9xQa"])).as_deref(),
        Some("share:k3Jd9xQa")
    );
    assert_eq!(link_arg(args(&["--open=addons"])), None);
    assert!(has_link(&args(&["SWOFTY://profile/bad", "--open=join:x"])));
    assert!(!has_link(&args(&[
        "--open=addons",
        "swofty-launcher://x",
        "C:\\swofty"
    ])));
}

#[test]
fn a_shared_profile_reads_with_fields_left_out() {
    let s: Shared =
        serde_json::from_value(json!({"code": "k3Jd9xQa", "game": "f1_25", "title": "x"})).unwrap();
    assert_eq!(s.link(), "https://launcher.swofty.net/p/?k3Jd9xQa");
    assert!(s.addons.is_empty() && s.options.is_empty() && s.shader.is_none());
    let s = shared(
        json!([{"id": CORE, "builtin": true}, {"id": "a.one", "listed": true}]),
        json!({}),
        Value::Null,
    );
    assert_eq!(
        s.browser_addons().map(|e| e.id.as_str()).collect::<Vec<_>>(),
        vec!["a.one"]
    );
    assert!(s.addons[0].on && !s.addons[1].gone());
}
