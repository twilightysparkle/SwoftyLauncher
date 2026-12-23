use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::manifest::AddonOption;

pub const MAX_VISIBILITY_DEPTH: usize = 4;

/// One comparison against another option in the same manifest.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum VisibleWhen {
    #[default]
    #[serde(skip)]
    Always,
    /// A constant false keeps plugin-maintained values off all three settings lists.
    Constant(bool),
    Equals {
        option: String,
        equals: Value,
    },
    NotEquals {
        option: String,
        not_equals: Value,
    },
}

impl VisibleWhen {
    pub fn is_always(&self) -> bool {
        matches!(self, Self::Always | Self::Constant(true))
    }

    pub fn is_never(&self) -> bool {
        matches!(self, Self::Constant(false))
    }

    fn comparison(&self) -> Option<(&str, &Value, bool)> {
        match self {
            Self::Always | Self::Constant(_) => None,
            Self::Equals { option, equals } => Some((option, equals, false)),
            Self::NotEquals { option, not_equals } => Some((option, not_equals, true)),
        }
    }
}

/// The source is a manifest index, never a row number. Comparing state indices
/// gives the game the same slider precision and choice semantics as the launcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisibilityTest {
    pub source: usize,
    pub state: usize,
    pub negate: bool,
}

impl VisibilityTest {
    pub fn matches(self, current: usize) -> bool {
        (self.state == current) != self.negate
    }
}

/// Resolve forward references once per list. Flatten each chain so consumers
/// only test the current values, including those outside the current menu.
pub fn visibility_tests(options: &[AddonOption]) -> Result<Vec<Vec<VisibilityTest>>, String> {
    let mut tests = vec![Vec::new(); options.len()];
    if options.iter().all(|o| o.visible_when.is_always()) {
        return Ok(tests);
    }
    let ids: BTreeMap<_, _> = options
        .iter()
        .enumerate()
        .map(|(i, o)| (o.id.as_str(), i))
        .collect();
    for (i, row) in tests.iter_mut().enumerate() {
        let mut current = i;
        while let Some((id, value, negate)) = options[current].visible_when.comparison() {
            let error = |why: &str| format!("option {}: visible_when {why}", options[i].id);
            let Some(&source) = ids.get(id) else {
                return Err(error(&format!("names unknown option {id:?}")));
            };
            if source == i || row.iter().any(|test: &VisibilityTest| test.source == source) {
                return Err(error(&format!("has a cycle through {id}")));
            }
            if row.len() == MAX_VISIBILITY_DEPTH {
                return Err(error(&format!("exceeds {MAX_VISIBILITY_DEPTH} comparisons")));
            }
            let Some(state) = options[source].index(value) else {
                return Err(error(&format!("{value} is not a valid value for {id}")));
            };
            row.push(VisibilityTest {
                source,
                state,
                negate,
            });
            current = source;
        }
    }
    Ok(tests)
}
