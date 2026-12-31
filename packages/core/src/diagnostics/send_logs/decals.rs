//! The decal sets the load-stall reports name, each with the addon that adds it, from the list the build writes in
//! `state/build-steps.log`.

use std::collections::BTreeSet;

/// Before a car's decals in a load-stall report.
const NAMED: &str = "decals as set:area:";
/// Before the list of the sets addons add, which every build writes.
pub(crate) const LISTED: &str = "decal sets added by addons: ";
/// In place of that list for a build that did not read the database.
pub(crate) const UNLISTED: &str = "not known";

pub(super) fn lines<'a>(stalls: impl Iterator<Item = &'a str>, build: &str) -> Vec<String> {
    let sets: BTreeSet<u32> = stalls
        .flat_map(str::lines)
        .filter_map(|l| l.split_once(NAMED))
        .flat_map(|(_, decals)| decals.split_whitespace())
        .filter_map(|d| d.split_once(':')?.0.parse().ok())
        .collect();
    let newest = build.rsplit_once(LISTED).map(|(_, list)| list);
    sets.into_iter()
        .map(|id| {
            let Some(list) = newest else {
                return format!("decal set {id}: not read (the build log lists no sets)");
            };
            if list.lines().next() == Some(UNLISTED) {
                return format!("decal set {id}: not known (the last build did not list its sets)");
            }
            let key = format!("decal set {id} (");
            list.lines()
                .find_map(|l| l.find(&key).map(|at| l[at..].to_owned()))
                .unwrap_or_else(|| format!("decal set {id}: game file"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPORT: &str =
        "      livery id 230, decals as set:area: 451:22 774:23 774:24 none:5 not read and 2 more\n";

    #[test]
    fn each_set_is_named_once_from_the_newest_list() {
        let build = "20261230-100000 decal sets added by addons: 1\n\
                     20261230-100000 decal set 451 (old) is added by old.addon\n\
                     20261231-100000 decal sets added by addons: 1\n\
                     20261231-100000 decal set 774 (mercedes_benz_p) is added by some.addon\n";
        assert_eq!(
            lines([REPORT, REPORT].into_iter(), build),
            [
                "decal set 451: game file",
                "decal set 774 (mercedes_benz_p) is added by some.addon",
            ]
        );
    }

    #[test]
    fn a_later_build_with_no_list_does_not_leave_an_older_one_in_use() {
        let build = "20261230-100000 decal sets added by addons: 1\n\
                     20261230-100000 decal set 774 (old) is added by old.addon\n\
                     20261231-100000 decal sets added by addons: not known\n";
        assert_eq!(
            lines([REPORT].into_iter(), build)[1],
            "decal set 774: not known (the last build did not list its sets)"
        );
    }

    #[test]
    fn a_build_log_without_a_list_leaves_the_sets_unread() {
        assert_eq!(
            lines([REPORT].into_iter(), "20261231-100000 phase build.write 3\n")[0],
            "decal set 451: not read (the build log lists no sets)"
        );
        assert!(lines(["no cars here"].into_iter(), "").is_empty());
    }
}
