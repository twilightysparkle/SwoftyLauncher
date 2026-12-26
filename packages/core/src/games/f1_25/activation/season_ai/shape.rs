use std::sync::OnceLock;

use swofty_formats::erp::{ErpFile, Resource};
use swofty_formats::pkg::{Node, Pkg, Value};

use super::{
    Fit, Original, VpSet, axes, data_in, field, first_data, floats, loaded, parse_vp, pkg_from, sets,
    variation,
};

/// What decides whether AI data can be scaled at all, without the speeds, which only decide the result: scaling
/// needs an added track's data, the season's and the 2025 original's to have the same sets in the same order.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    variation: Option<String>,
    corners: Option<Vec<Corner>>,
    laps: Option<Vec<Vec<Lap>>>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Corner {
    axes: [Option<Value>; 2],
    speeds: Option<usize>,
    radii: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Lap {
    axes: [u8; 20],
    empty: bool,
}

impl Corner {
    fn of(set: &Node) -> Self {
        let axis = |key: &str| match field(set, key) {
            Some(Node::Val(v)) => Some(v.value.clone()),
            _ => None,
        };
        let count = |key: &str| Some(floats(field(set, key)?)?.len());
        Self {
            axes: ["grip", "weather_tyre"].map(axis),
            speeds: count("speedList"),
            radii: count("distanceList"),
        }
    }

    fn lines_up(&self, season: &Self, fit: Fit) -> bool {
        self.axes == season.axes
            && self.speeds.is_some()
            && season.speeds.is_some()
            && (self.speeds == season.speeds
                || (fit.resamples_corners() && self.radii == self.speeds && season.radii == season.speeds))
    }
}

impl Lap {
    fn of(set: &VpSet) -> Self {
        Self {
            axes: axes(set),
            empty: set.times.is_empty(),
        }
    }
}

fn corners_of(pkg: &Pkg) -> Option<Vec<Corner>> {
    Some(sets(pkg)?.iter().map(Corner::of).collect())
}

fn laps_of(data: &[u8]) -> Option<Vec<Vec<Lap>>> {
    let blocks = parse_vp(data)?;
    Some(
        blocks
            .iter()
            .map(|b| b.sets.iter().map(Lap::of).collect())
            .collect(),
    )
}

fn same_laps(added: &[Vec<Lap>], season: &[Vec<Lap>]) -> bool {
    !added.is_empty()
        && added.len() == season.len()
        && added
            .iter()
            .zip(season)
            .all(|(a, s)| a.len() == s.len() && a.iter().zip(s).all(|(a, s)| a.axes == s.axes && !a.empty))
}

impl Shape {
    pub fn of(resources: &[Resource]) -> Self {
        let data = |ext: &str| data_in(resources, ext);
        let pkg = |ext: &str| Pkg::parse(&data(ext)?).ok();
        Self {
            variation: pkg("acpd").and_then(|p| variation(&p)),
            corners: pkg("copd").and_then(|p| corners_of(&p)),
            laps: data("vp_times").and_then(|d| laps_of(&d)),
        }
    }

    /// Whether renaming the team `name` in the data could change its shape.
    pub fn names(&self, name: &str) -> bool {
        let named = |axis: &Option<Value>| matches!(axis, Some(Value::Str(s)) if s == name);
        self.variation.as_deref() == Some(name)
            || self.corners.iter().flatten().any(|c| c.axes.iter().any(named))
    }

    pub(super) fn is_level_of(&self, season: &Original) -> bool {
        self.variation.is_some() && self.variation.as_ref() == season.variation()
    }

    /// False only when no 2025 original can make the season's data fit: it would have to have the same sets as
    /// both, which differ.
    pub(super) fn lines_up(&self, season: &Original, fit: Fit) -> bool {
        let corners = matches!(
            (&self.corners, season.corners()),
            (Some(a), Some(s)) if a.len() == s.len() && a.iter().zip(s).all(|(a, s)| a.lines_up(s, fit))
        );
        corners && matches!((&self.laps, season.laps()), (Some(a), Some(s)) if same_laps(a, s))
    }
}

impl Original {
    /// What `of` makes of the archive's data of this type, kept once the archive could be read.
    fn kept<'a, T>(
        &self,
        kept: &'a OnceLock<Option<T>>,
        ext: &str,
        of: impl FnOnce(&[u8]) -> Option<T>,
    ) -> Option<&'a T> {
        if kept.get().is_none() {
            let resource = loaded(&ErpFile::open(&self.path).ok()?, ext).ok()?;
            let found = resource.and_then(|r| of(&first_data(&r)?));
            kept.get_or_init(|| found);
        }
        kept.get()?.as_ref()
    }

    fn variation(&self) -> Option<&String> {
        self.kept(&self.read.variation, "acpd", |data| variation(&pkg_from(data)?))
    }

    fn corners(&self) -> Option<&Vec<Corner>> {
        self.kept(&self.read.corners, "copd", |data| corners_of(&pkg_from(data)?))
    }

    fn laps(&self) -> Option<&Vec<Vec<Lap>>> {
        self.kept(&self.read.laps, "vp_times", laps_of)
    }
}
