//! What a check finds, at what level, and the report the findings of one edit add up to.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ui::catalog::EngineRule;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Level {
    Hard,
    Warn,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Finding {
    pub level: Level,
    pub code: String,
    pub node_type: String,
    pub name: String,
    pub at: String,
    pub message: String,
    pub source: String,
    /// How many more findings of the same kind the file has, which a shortened report leaves out after this one.
    pub more: usize,
}

impl Finding {
    pub fn warn(code: &str, node_type: &str, name: &str, at: &str, message: String) -> Self {
        Self {
            level: Level::Warn,
            code: code.to_owned(),
            node_type: node_type.to_owned(),
            name: name.to_owned(),
            at: at.to_owned(),
            message,
            source: "catalogue".into(),
            more: 0,
        }
    }

    pub(super) fn stock_diff(code: &str, node_type: &str, name: &str, at: &str, message: String) -> Self {
        Self {
            source: "stock diff".into(),
            ..Self::warn(code, node_type, name, at, message)
        }
    }

    pub(super) fn engine(rule: &EngineRule, at: &str, message: String) -> Self {
        Self {
            level: Level::Hard,
            source: rule.cite(),
            ..Self::warn(&rule.id, "", "", at, message)
        }
    }

    pub(super) fn hard(code: &str, at: &str, message: String, source: &str) -> Self {
        Self {
            level: Level::Hard,
            source: source.to_owned(),
            ..Self::warn(code, "", "", at, message)
        }
    }
}

impl std::fmt::Display for Finding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {} [{}]", self.at, self.message, self.source)?;
        match self.more {
            0 => Ok(()),
            n => write!(f, " (and {n} more like this in the file)"),
        }
    }
}

/// How many warnings of one kind a shortened report names for a file.
const SHOWN: usize = 3;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Report {
    pub hard: Vec<Finding>,
    pub warnings: Vec<Finding>,
}

impl Report {
    pub fn add(&mut self, f: Finding) {
        match f.level {
            Level::Hard => self.hard.push(f),
            Level::Warn => self.warnings.push(f),
        }
    }

    pub fn extend(&mut self, other: Report) {
        self.hard.extend(other.hard);
        self.warnings.extend(other.warnings);
    }

    /// This report of one file with the first [`SHOWN`] warnings of each rule and node type, the last of them with the
    /// number left out. A menu that repeats one pattern gives thousands, which would hide every other warning.
    pub fn shortened(mut self) -> Self {
        let mut seen: BTreeMap<(String, String), (usize, usize)> = BTreeMap::new();
        let mut kept: Vec<Finding> = Vec::new();
        for f in std::mem::take(&mut self.warnings) {
            let (count, last) = seen.entry((f.code.clone(), f.node_type.clone())).or_default();
            *count += 1;
            if *count > SHOWN {
                kept[*last].more += 1;
            } else {
                *last = kept.len();
                kept.push(f);
            }
        }
        self.warnings = kept;
        self
    }
}
