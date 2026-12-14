//! How many times a track's world places each SpeedTree model, for the warning a placed track package gets when one
//! tree model is placed more often than F1 25 draws.

use std::collections::BTreeMap;

use swofty_formats::pkg::{Node, Obj, Pkg};

/// The most instances of one SpeedTree model, summed over all world layers of a track, that F1 25 has been seen to
/// draw. In game, a track with four tree models at 3900 instances each was drawn whole, and the same track with 6002
/// of one tree model and 4131 of another drew nothing at all (no ground, no buildings, only the crowds) while its
/// collision and AI ran on. 4096 is the power of two between those counts; the exact cap was not found in the game's
/// code, so this is a warning and not a refusal. Models that are not SpeedTree trees are not capped like this: the
/// same track drew 18148 instances of one board model.
pub const TREE_LIMIT: usize = 4096;
/// The count per tree model that was drawn in game, the one to keep to.
pub const SEEN_DRAWN: usize = 3900;

/// The SpeedTree model an instance draws: the file name, without the extension, of its `overrides.Model.model`
/// (an `.idf` URI) when the model lies in a `speedtree` folder or its name starts with `st_`. Other instances (boards,
/// barriers, cameras, triggers) give none.
fn tree_of(overrides: &Obj) -> Option<&str> {
    let uri = overrides
        .get("Model")?
        .as_obj()?
        .get("model")?
        .as_val()?
        .as_str()?;
    let path = uri.split('?').next()?;
    let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
    let (name, _) = file.split_once(".idf")?;
    let tree = name.starts_with("st_") || dir.split('/').any(|d| d.eq_ignore_ascii_case("speedtree"));
    (tree && !name.is_empty()).then_some(name)
}

/// Adds the SpeedTree instances of one WOInstances layer to `counts`, per model.
pub fn count_layer(layer: &Pkg, counts: &mut BTreeMap<String, usize>) {
    let Some(instances) = layer
        .root
        .as_obj()
        .and_then(|o| o.get("instances"))
        .and_then(Node::as_arr)
    else {
        return;
    };
    for inst in &instances.items {
        if let Some(model) = inst
            .as_obj()
            .and_then(|o| o.get("overrides"))
            .and_then(Node::as_obj)
            .and_then(tree_of)
        {
            *counts.entry(model.to_owned()).or_default() += 1;
        }
    }
}

/// The tree models placed more than [`TREE_LIMIT`] times, the most placed first.
pub fn over_limit(counts: &BTreeMap<String, usize>) -> Vec<(&str, usize)> {
    let mut over: Vec<(&str, usize)> = counts
        .iter()
        .filter(|(_, n)| **n > TREE_LIMIT)
        .map(|(m, n)| (m.as_str(), *n))
        .collect();
    over.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    over
}

/// The note for a track with a tree model placed more than [`TREE_LIMIT`] times; none when every model fits.
pub fn note(counts: &BTreeMap<String, usize>) -> Option<String> {
    let over = over_limit(counts);
    if over.is_empty() {
        return None;
    }
    let list = over
        .iter()
        .map(|(m, n)| format!("{m} {n} times"))
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "its world places the tree model{} {list}; F1 25 draws nothing of a track (only the crowds) when one \
         SpeedTree model has more than about {TREE_LIMIT} instances over all its world layers, so keep each tree \
         model at {SEEN_DRAWN} or fewer and use more different tree models for more forest",
        if over.len() == 1 { "" } else { "s" }
    ))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use swofty_formats::pkg::{Arr, Val};

    const TREES: &str = "eaid://environment_package/core_assets/speedtree/idf";

    fn instance(name: &str, model: Option<&str>) -> Node {
        let mut overrides = Vec::new();
        if let Some(model) = model {
            overrides.push((
                Val::str("Model"),
                Node::Obj(Obj::new(vec![(
                    Val::str("model"),
                    Node::Val(Val::str(format!("{model}?context=render"))),
                )])),
            ));
        }
        Node::Obj(Obj::new(vec![
            (Val::str("name"), Node::Val(Val::str(name))),
            (Val::str("template"), Node::Val(Val::str("StaticObject"))),
            (Val::str("overrides"), Node::Obj(Obj::new(overrides))),
        ]))
    }

    pub(crate) fn layer(instances: Vec<Node>) -> Pkg {
        Pkg {
            name: *b"WOIN",
            root: Node::Obj(Obj::new(vec![
                (Val::str("instances"), Node::Arr(Arr::new(instances))),
                (Val::str("layer"), Node::Val(Val::str("speedtrees"))),
            ])),
            vca: Vec::new(),
            layout: None,
        }
    }

    pub(crate) fn trees(model: &str, n: usize) -> Vec<Node> {
        let uri = format!("{TREES}/{model}/{model}_a_01.idf");
        (0..n)
            .map(|i| instance(&format!("{model}${i}"), Some(&uri)))
            .collect()
    }

    fn count(layers: &[Pkg]) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for l in layers {
            count_layer(l, &mut counts);
        }
        counts
    }

    #[test]
    fn counts_tree_instances_per_model_over_all_layers() {
        let mut first = trees("st_spruce", 3);
        first.push(instance(
            "board",
            Some("eaid://environment_package/core_assets/boards/idf/board_a.idf"),
        ));
        first.push(instance("pine", Some("eaid://some_pack/st_pine_b_02.idf")));
        first.push(instance("camera", None));
        first.push(Node::Val(Val::str("not an instance")));
        let counts = count(&[
            layer(first),
            layer(trees("st_spruce", 2)),
            layer(trees("st_birch", 1)),
        ]);
        assert_eq!(
            counts,
            BTreeMap::from([
                ("st_birch_a_01".to_owned(), 1),
                ("st_pine_b_02".to_owned(), 1),
                ("st_spruce_a_01".to_owned(), 5),
            ])
        );
        assert_eq!(note(&counts), None);
    }

    #[test]
    fn a_layer_survives_the_package_format() {
        let bytes = layer(trees("st_spruce", 4)).to_bytes().unwrap();
        let counts = count(&[Pkg::parse(&bytes).unwrap()]);
        assert_eq!(counts, BTreeMap::from([("st_spruce_a_01".to_owned(), 4)]));
    }

    #[test]
    fn a_track_that_fits_gets_no_note() {
        let counts = count(&[
            layer(trees("st_spruce", SEEN_DRAWN)),
            layer(trees("st_birch", TREE_LIMIT)),
        ]);
        assert!(over_limit(&counts).is_empty());
        assert_eq!(note(&counts), None);
    }

    #[test]
    fn many_boards_are_not_capped() {
        let uri = "eaid://environment_package/core_assets/boards/idf/board_a.idf";
        let boards = (0..TREE_LIMIT + 1)
            .map(|i| instance(&format!("b${i}"), Some(uri)))
            .collect();
        assert_eq!(note(&count(&[layer(boards)])), None);
    }

    #[test]
    fn a_tree_model_placed_too_often_is_named_with_its_count() {
        let counts = count(&[
            layer(trees("st_spruce", 4000)),
            layer(trees("st_spruce", 2002)),
            layer(trees("st_birch", 4131)),
            layer(trees("st_oak", 3900)),
        ]);
        assert_eq!(
            over_limit(&counts),
            [("st_spruce_a_01", 6002), ("st_birch_a_01", 4131)]
        );
        assert_eq!(
            note(&counts).unwrap(),
            "its world places the tree models st_spruce_a_01 6002 times, st_birch_a_01 4131 times; F1 25 draws \
             nothing of a track (only the crowds) when one SpeedTree model has more than about 4096 instances over \
             all its world layers, so keep each tree model at 3900 or fewer and use more different tree models for \
             more forest"
        );
        let one = count(&[layer(trees("st_birch", TREE_LIMIT + 1))]);
        assert!(
            note(&one)
                .unwrap()
                .starts_with("its world places the tree model st_birch_a_01 4097 times;")
        );
    }
}
