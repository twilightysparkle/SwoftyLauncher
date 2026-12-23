use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{AddonManifest, Binds, OptionType};
use crate::option::valid_option_id;

pub const MAX_GRAPHS: usize = 8;
pub const MAX_GRAPH_LABEL: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GraphAxis {
    Ms,
    Percent,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GraphColour {
    #[default]
    White,
    Red,
    Green,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingGraph {
    pub id: String,
    pub label: String,
    pub x: GraphAxis,
    #[serde(default)]
    pub colour: GraphColour,
}

pub(super) fn read<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<SettingGraph>, D::Error> {
    SettingGraph::deserialize(d).map(Some)
}

pub(super) fn validate(manifest: &AddonManifest) -> Result<(), String> {
    let mut graphs = BTreeMap::new();
    for row in &manifest.options {
        let Some(g) = &row.graph else { continue };
        let fail = |why: &str| format!("option {}: graph {why}", row.id);
        if manifest.operations.native.is_empty() {
            return Err(fail("requires a native plugin"));
        }
        if row.binds != Binds::Native
            || row.hidden
            || row.visible_when.is_never()
            || row.kind == OptionType::Action
        {
            return Err(fail("requires a visible native setting with a value"));
        }
        if !valid_option_id(&g.id) {
            return Err(fail("id must follow the option id rules"));
        }
        if g.label.trim().is_empty()
            || g.label.chars().any(char::is_control)
            || g.label.chars().count() > MAX_GRAPH_LABEL
        {
            return Err(fail(&format!(
                "label must be one line of 1 to {MAX_GRAPH_LABEL} characters"
            )));
        }
        if let Some(previous) = graphs.insert(&g.id, g)
            && previous != g
        {
            return Err(fail(&format!("{} has conflicting definitions", g.id)));
        }
        if graphs.len() > MAX_GRAPHS {
            return Err(fail(&format!("limit is {MAX_GRAPHS} distinct IDs per addon")));
        }
    }
    Ok(())
}
