//! The pit graphics' info line: a label over a value, under the pit window graphic and the pit lane
//! timer, that an addon with `hud.pit_info` fills from native code (`set_pit_info`). Each graphic gets a
//! new block in its scene, under the stock elements, and a group in its template whose texts read
//! `#ui_menu_data.swofty.pit_info`. Stock elements and nodes are left as they are.

use swofty_formats::pkg::{Node, Pkg, Val};

use super::idf;
use super::mfd::template_mut;
use super::node::*;
use super::stock_rows::TONES;
use crate::Result;

pub const DATA: &str = "#ui_menu_data.swofty.pit_info";
pub const STATE: &str = "pit_info";
const BLOCK: &str = "swofty_pit_info";
const BLOCK_LABEL: &str = "swofty_pit_info_label";
const BLOCK_VALUE: &str = "swofty_pit_info_value";
const IDENTITY: [f64; 4] = [-0.0, -0.0, 0.0, -1.0];

struct Placed {
    from: &'static str,
    at: [f64; 3],
    scale: [f64; 3],
}

pub struct Graphic {
    pub template: &'static str,
    pub scene: &'static str,
    parent: &'static str,
    group_from: &'static str,
    text_from: &'static str,
    block_from: &'static str,
    at: [f64; 3],
    label: Placed,
    value: Placed,
}

pub const GRAPHICS: [Graphic; 2] = [
    Graphic {
        template: "hud_pit_window",
        scene: "eaid://ui_package/art/osd/components/pit_stop/pit_lane_open.idf",
        parent: "content",
        group_from: "content.aws_insights",
        text_from: "content.title",
        block_from: "title",
        at: [0.0, -3.15, 0.0],
        label: Placed {
            from: "stop_text",
            at: [0.0, -0.27, 0.0],
            scale: [1.0, 1.0, 1.0],
        },
        value: Placed {
            from: "title_text",
            at: [0.0, -0.62, 0.0],
            scale: [1.0, 1.0, 1.0],
        },
    },
    Graphic {
        template: "hud_pit_lane_timer",
        scene: "eaid://ui_package/art/osd/components/pit_stop/pit_lane_time.idf",
        parent: "osd_visibility_option.pit_timer",
        group_from: "osd_visibility_option.pit_timer.penalty",
        text_from: "osd_visibility_option.pit_timer.pit_lane_title",
        block_from: "boundless",
        at: [0.0, -1.04, 0.0],
        label: Placed {
            from: "text_pit",
            at: [0.0, -0.2, 0.0],
            scale: [1.0, 1.0, 1.0],
        },
        value: Placed {
            from: "text_pit_lane_time",
            at: [0.0, -0.48, 0.0],
            scale: [1.0, 1.0, 1.0],
        },
    },
];

/// The line's entry in `ui_menu_data.swofty`: hidden, white, empty until the core writes it.
pub fn state() -> (String, Node) {
    let entries: Vec<(String, Node)> = [
        ("label", uidb_var("label", "uistring", s(""))),
        ("text", uidb_var("text", "uistring", s(""))),
        ("visible", uidb_var("visible", "bool", boolv(false))),
        ("tone_white", uidb_var("tone_white", "bool", boolv(true))),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .chain(TONES.iter().map(|(t, _)| {
        let key = format!("tone_{t}");
        (key.clone(), uidb_var(&key, "bool", boolv(false)))
    }))
    .collect();
    (STATE.to_owned(), uidb_dict(STATE, entries))
}

fn at<'a>(root: &'a Node, path: &str) -> Result<&'a Node> {
    let mut n = root;
    for part in path.split('.') {
        n = n.child(part)?;
    }
    Ok(n)
}

fn bind_text(n: &mut Node, entry: &str) -> Result<()> {
    let p = n.props_mut()?;
    p.set("text", prop(s(""), Some(entry)));
    p.set("localise", obj(vec![("value", Node::Val(Val::bool(false)))]));
    Ok(())
}

fn text_node(stock: &Node, parent: &str, name: &str, slot: &str, entry: &str) -> Result<Node> {
    let mut n = clone_node(stock, parent, name)?;
    *n.slot_mut(CHILDREN)? = vec![];
    *n.slot_mut(COMMANDS)? = vec![];
    *n.slot_mut(EVENTS)? = vec![];
    super::career_select::set_layout(&mut n, slot)?;
    bind_text(&mut n, entry)?;
    Ok(n)
}

fn group(g: &Graphic, root: &Node) -> Result<Node> {
    let parent = format!("{}.{}", g.template, g.parent);
    let path = format!("{parent}.{BLOCK}");
    let mut n = clone_node(at(root, g.group_from)?, &parent, BLOCK)?;
    *n.slot_mut(COMMANDS)? = vec![];
    *n.slot_mut(EVENTS)? = vec![];
    super::career_select::set_layout(&mut n, BLOCK)?;
    let p = n.props_mut()?;
    for key in ["dataContext", "enabled", "colourOverride"] {
        p.drop_key(key);
    }
    p.set("visible", prop(boolv(false), Some(&format!("{DATA}.visible"))));
    let stock = at(root, g.text_from)?;
    let label = text_node(stock, &path, "label", BLOCK_LABEL, &format!("{DATA}.label"))?;
    let mut kids = vec![label];
    let mut value = text_node(stock, &path, "value", BLOCK_VALUE, &format!("{DATA}.text"))?;
    value
        .props_mut()?
        .set("visible", prop(boolv(true), Some(&format!("{DATA}.tone_white"))));
    for (tone, colour) in TONES {
        let mut v = text_node(
            stock,
            &path,
            &format!("value_{tone}"),
            &tone_element(tone),
            &format!("{DATA}.text"),
        )?;
        let p = v.props_mut()?;
        p.set(
            "colourOverride",
            obj(vec![("value", Node::Val(Val::raw(*b"rgba", *colour)))]),
        );
        p.set(
            "visible",
            prop(boolv(false), Some(&format!("{DATA}.tone_{tone}"))),
        );
        kids.push(v);
    }
    kids.insert(1, value);
    *n.slot_mut(CHILDREN)? = kids;
    fix_ids(&mut n, Some(&parent));
    Ok(n)
}

/// The HUD templates with the info group in each pit graphic.
pub fn templates(data: &[u8]) -> Result<Vec<u8>> {
    edit(data, |p| add_groups(root_obj(p)?.at_mut("Templates")?.a_mut()?))
}

/// Adds the info group to each pit graphic's template. A template that has it already is kept.
fn add_groups(root_list: &mut [Node]) -> Result<()> {
    for g in &GRAPHICS {
        let root = template_mut(root_list, g.template)?;
        if at(root, &format!("{}.{BLOCK}", g.parent)).is_ok() {
            continue;
        }
        let n = group(g, root)?;
        root.find_mut(g.parent)?.slot_mut(CHILDREN)?.push(n);
    }
    Ok(())
}

fn tone_element(tone: &str) -> String {
    format!("{BLOCK_VALUE}_{tone}")
}

fn guid(k: usize) -> String {
    format!("5f17a1f0-0000-4000-8000-{k:012x}")
}

fn placed(scene: &Node, p: &Placed, name: &str, k: usize) -> Result<Node> {
    let src = idf::find(scene, p.from).ok_or_else(|| err(format!("the scene has no {}", p.from)))?;
    let mut e = idf::detached(src);
    idf::rename(&mut e, name)?;
    idf::clear_list(&mut e, "anims")?;
    idf::clear_list(&mut e, "children")?;
    idf::set_param(&mut e, "guid", Val::str(guid(k)))?;
    let rot = idf::rotation(src).unwrap_or(IDENTITY);
    idf::set_transform(&mut e, p.at, rot, p.scale)?;
    Ok(e)
}

/// The graphic's scene with the info block appended to its root: a label, a value and a value for each
/// tone, copies of stock text elements without their animations. They carry no text of their own, so the
/// block draws nothing where no template binds it. A scene that has the block already is kept.
pub fn scene(data: &[u8], g: &Graphic) -> Result<Vec<u8>> {
    let mut doc = Pkg::parse(data)?;
    let entry = idf::scenes_mut(&mut doc)?
        .first_mut()
        .ok_or_else(|| err(format!("{} has no scenes", g.scene)))?;
    if idf::scene_name(entry) != Some(idf::scene_id(g.scene)) {
        return Err(err(format!("not {}", g.scene)));
    }
    let root = entry.o_mut()?.at_mut("scene")?;
    if idf::find(root, BLOCK).is_some() {
        return Ok(data.to_vec());
    }
    let from =
        idf::find(root, g.block_from).ok_or_else(|| err(format!("{} has no {}", g.scene, g.block_from)))?;
    let mut block = idf::detached(from);
    idf::rename(&mut block, BLOCK)?;
    idf::clear_list(&mut block, "anims")?;
    idf::clear_list(&mut block, "geoms")?;
    idf::clear_list(&mut block, "children")?;
    idf::set_param(&mut block, "guid", Val::str(guid(0)))?;
    idf::set_transform(&mut block, g.at, IDENTITY, [1.0, 1.0, 1.0])?;
    let mut kids = vec![
        placed(root, &g.label, BLOCK_LABEL, 2)?,
        placed(root, &g.value, BLOCK_VALUE, 3)?,
    ];
    for (k, (tone, _)) in TONES.iter().enumerate() {
        kids.push(placed(root, &g.value, &tone_element(tone), 4 + k)?);
    }
    idf::children_mut(&mut block)?.extend(kids);
    idf::recompute_ids(&mut block, BLOCK)?;
    idf::children_mut(root)?.push(block);
    idf::relookup(entry)?;
    let out = doc.to_bytes()?;
    let back = Pkg::parse(&out)?;
    if back.to_bytes()? != out {
        return Err(err(format!("the patched {} does not round-trip", g.scene)));
    }
    let mut bad = idf::xref_mismatches(&back)?;
    bad.extend(idf::id_problems(&back)?);
    if !bad.is_empty() {
        return Err(err(format!("{}: {}", g.scene, bad.join("; "))));
    }
    Ok(out)
}

#[cfg(test)]
mod real {
    use swofty_formats::pkg::Pkg;

    use super::*;
    use crate::ui::{catalog, check, mfd};

    fn file(var: &str, name: &str) -> Option<Vec<u8>> {
        let dir = std::env::var(var).ok()?;
        Some(std::fs::read(std::path::Path::new(&dir).join(name)).unwrap())
    }

    fn layout_id(n: &Node) -> u32 {
        let group = n.slot(LAYOUT).unwrap().first().unwrap().as_arr().unwrap();
        let step = group.items.last().unwrap().as_obj().unwrap();
        step.get("nodeId").unwrap().as_val().unwrap().as_u32().unwrap()
    }

    fn prop_entry<'a>(n: &'a Node, key: &str) -> Option<&'a str> {
        n.props()
            .ok()?
            .get(key)?
            .as_obj()?
            .get("dbentry")?
            .as_val()?
            .as_str()
    }

    #[test]
    fn each_pit_scene_gets_the_block_under_its_own_elements() {
        for g in &GRAPHICS {
            let name = g.scene.rsplit('/').next().unwrap();
            let Some(stock) = file("SWOFTY_PIT_SCENES", name) else {
                return;
            };
            let out = scene(&stock, g).unwrap();
            assert!(scene(&out, g).unwrap() == out, "not idempotent");
            let p = Pkg::parse(&out).unwrap();
            let root = idf::scenes(&p).unwrap()[0]
                .as_obj()
                .unwrap()
                .get("scene")
                .unwrap();
            let before = idf::id_map(
                idf::scenes(&Pkg::parse(&stock).unwrap()).unwrap()[0]
                    .as_obj()
                    .unwrap()
                    .get("scene")
                    .unwrap(),
            );
            let after = idf::id_map(root);
            for (path, id) in &before {
                assert_eq!(after.get(path), Some(id), "{name}: {path} moved");
            }
            let block = idf::find(root, BLOCK).unwrap();
            let pos = idf::position(block).unwrap();
            assert!(pos.iter().zip(g.at).all(|(a, b)| (a - b).abs() < 1e-5), "{pos:?}");
            let tones: Vec<String> = TONES.iter().map(|(t, _)| tone_element(t)).collect();
            let kids = [BLOCK_LABEL, BLOCK_VALUE]
                .into_iter()
                .chain(tones.iter().map(String::as_str));
            for kid in kids {
                let e = idf::find(block, kid).unwrap();
                assert!(
                    e.as_obj()
                        .unwrap()
                        .get("anims")
                        .unwrap()
                        .as_arr()
                        .unwrap()
                        .items
                        .is_empty()
                );
            }
            assert_eq!(after.len(), before.len() + 3 + TONES.len());
        }
    }

    #[test]
    fn each_pit_template_gets_the_group_bound_to_the_data() {
        let Ok(path) = std::env::var("SWOFTY_HUD_TEMPLATES") else {
            return;
        };
        let stock = std::fs::read(path).unwrap();
        let out = templates(&stock).unwrap();
        assert!(templates(&out).unwrap() == out, "not idempotent");
        let t = Pkg::parse(&out).unwrap();
        for g in &GRAPHICS {
            let at_path = format!("{}.{}.{BLOCK}", g.template, g.parent);
            let n = node_at(&t.root, &find_path(&t.root, &at_path).unwrap()).unwrap();
            assert_eq!(layout_id(n), swofty_formats::hash::djb2(BLOCK));
            assert_eq!(prop_entry(n, "visible"), Some(format!("{DATA}.visible").as_str()));
            let names: Vec<&str> = n
                .slot(CHILDREN)
                .unwrap()
                .iter()
                .filter(|c| c.is_node())
                .map(|c| c.name())
                .collect();
            assert_eq!(
                names,
                ["label", "value", "value_green", "value_amber", "value_red"]
            );
            let label = n.child("label").unwrap();
            assert_eq!(layout_id(label), swofty_formats::hash::djb2(BLOCK_LABEL));
            assert_eq!(prop_entry(label, "text"), Some(format!("{DATA}.label").as_str()));
            let value = n.child("value").unwrap();
            assert_eq!(layout_id(value), swofty_formats::hash::djb2(BLOCK_VALUE));
            assert_eq!(prop_entry(value, "text"), Some(format!("{DATA}.text").as_str()));
            assert_eq!(
                prop_entry(value, "visible"),
                Some(format!("{DATA}.tone_white").as_str())
            );
            for (tone, _) in TONES {
                let v = n.child(&format!("value_{tone}")).unwrap();
                assert_eq!(layout_id(v), swofty_formats::hash::djb2(tone_element(tone)));
                assert_eq!(
                    prop_entry(v, "visible"),
                    Some(format!("{DATA}.tone_{tone}").as_str())
                );
            }
        }
        let input = check::UiInput {
            resource: mfd::TEMPLATES,
            frag: "syst",
            data: &out,
            stock: Some(&stock),
        };
        let report = check::ui_edit(
            &input,
            &catalog::Scenes::default(),
            catalog::stock(),
            catalog::engine(),
        )
        .unwrap();
        let hard: Vec<String> = report.hard.iter().map(|h| h.to_string()).collect();
        assert!(hard.is_empty(), "{hard:#?}");
    }
}
