//! Mends the older collision tiles of an added track that F1 25 would read wrong; see [`super::collision`].
//!
//! Only the search tree over a tile's triangles changes: four neighbouring leaves become one until the game's
//! rebuilt list fits, and a leaf with too many triangles is divided. The vertices, triangles and materials stay
//! the same bytes, and every place still finds each triangle that touches it.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

use super::collision::{
    FIRST_LOST_START, MOST_LEAF_TRIANGLES, TileList, list_bytes, tile_list, tiles, u32_at,
};

const SWITCH: &str = "SWOFTY_TRACK_TILES";
/// The game counts a leaf's tall walls, those over 4 m, in 6 bits.
const MOST_TALL: usize = 63;
const TALL_METRES: f32 = 4.0;
/// The deepest tree that is read. Real tiles go 10 deep.
const DEEPEST_TREE: usize = 64;
/// How often a leaf is divided before its triangles count as meeting in one point.
const DEEPEST: usize = 16;
/// How far outside a part of a divided leaf, in metres, a triangle still goes into it.
const OVERLAP: f64 = 0.05;
/// The most triangles tested while the leaves of one tile are divided. Real tiles take a few thousand.
const MOST_TESTS: usize = 0x40_0000;
const EMPTY: u16 = 0xffff;
const LEAF: u16 = 0x8000;

/// Whether tiles are mended: only when `SWOFTY_TRACK_TILES` is `1` in the game's environment, where `launch.env` in
/// config.json overrides the launcher's own environment. No mended tile was driven on in the game yet.
pub fn wanted(launch_env: &BTreeMap<String, String>) -> bool {
    asked(launch_env, std::env::var(SWITCH).ok().as_deref())
}

fn asked(launch_env: &BTreeMap<String, String>, own: Option<&str>) -> bool {
    launch_env.get(SWITCH).map(String::as_str).or(own) == Some("1")
}

pub fn note(who: &str, tiles: &[String]) -> String {
    format!(
        "mended {} collision tile(s) of {who} that F1 25 would read wrong, without changing the ground or walls: {}",
        tiles.len(),
        tiles.join(", ")
    )
}

#[derive(Debug, Clone, PartialEq)]
enum Node {
    /// The triangles in this part of the tile, in ascending order.
    Leaf(Vec<u16>),
    /// Where its four parts are, one after the other.
    Parent(usize),
}

#[derive(Debug, Clone, Copy)]
struct Rect {
    x: [f32; 2],
    z: [f32; 2],
}

fn middle(side: [f32; 2]) -> f32 {
    side[0] + (side[1] - side[0]) * 0.5
}

impl Rect {
    /// Part `n` of the four: bit 0 is the upper half in x, bit 1 the lower half in z.
    fn part(self, n: usize) -> Self {
        let (x, z) = (middle(self.x), middle(self.z));
        Self {
            x: if n & 1 == 1 {
                [x, self.x[1]]
            } else {
                [self.x[0], x]
            },
            z: if n & 2 == 2 {
                [self.z[0], z]
            } else {
                [z, self.z[1]]
            },
        }
    }
}

struct Tree {
    nodes: Vec<Node>,
    parents: Vec<Option<usize>>,
    rects: Vec<Rect>,
}

/// A triangle seen from above, and how high it is.
struct Shape {
    corners: [[f64; 2]; 3],
    height: f32,
}

impl Shape {
    /// Whether the triangle comes within `margin` metres of `rect` seen from above.
    fn touches(&self, rect: Rect, margin: f64) -> bool {
        let sides = [rect.x, rect.z].map(|side| side.map(f64::from));
        let centre = sides.map(|[low, high]| (low + high) / 2.0);
        let half = sides.map(|[low, high]| (high - low) / 2.0 + margin);
        let corners = self.corners.map(|[x, z]| [x - centre[0], z - centre[1]]);
        let edges = [(0, 1), (1, 2), (2, 0)]
            .map(|(a, b): (usize, usize)| [corners[a][1] - corners[b][1], corners[b][0] - corners[a][0]]);
        [[1.0, 0.0], [0.0, 1.0]].iter().chain(&edges).all(|axis| {
            let reach = axis[0].abs() * half[0] + axis[1].abs() * half[1];
            let along = corners.map(|c| c[0] * axis[0] + c[1] * axis[1]);
            along.iter().any(|v| *v <= reach) && along.iter().any(|v| *v >= -reach)
        })
    }
}

struct Tile<'a> {
    data: &'a [u8],
    nodes: usize,
    triangles: usize,
    leaves: usize,
}

fn f32_at(data: &[u8], at: usize) -> Option<f32> {
    Some(f32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn leaf_ids(leaf: &[u8]) -> Option<Vec<u16>> {
    let mut id = u16::from_be_bytes(leaf.get(..2)?.try_into().ok()?);
    let mut ids = vec![id];
    for step in leaf.get(2..)? {
        if *step == 0xff {
            ids.sort_unstable();
            ids.dedup();
            return Some(ids);
        }
        id = id.checked_add(u16::from(*step))?;
        if *step != 0xfe {
            ids.push(id);
        }
    }
    None
}

fn leaf_bytes(ids: &[u16]) -> Vec<u8> {
    let mut out = ids[0].to_be_bytes().to_vec();
    for pair in ids.windows(2) {
        let mut step = pair[1] - pair[0];
        while step >= 0xfe {
            out.push(0xfe);
            step -= 0xfe;
        }
        out.push(step.to_le_bytes()[0]);
    }
    out.push(0xff);
    out
}

fn union<'a>(lists: impl IntoIterator<Item = &'a Vec<u16>>) -> Vec<u16> {
    let all: BTreeSet<u16> = lists.into_iter().flatten().copied().collect();
    all.into_iter().collect()
}

impl<'a> Tile<'a> {
    fn parse(data: &'a [u8]) -> Option<Self> {
        let (nodes, triangles, leaves) = (u32_at(data, 0x30)?, u32_at(data, 0x38)?, u32_at(data, 0x40)?);
        let count = u32_at(data, 0x1c)?;
        let ordered =
            0x44 <= nodes && nodes < triangles && triangles.checked_add(count.checked_mul(4)?)? <= leaves;
        (ordered && leaves <= data.len()).then_some(Self {
            data,
            nodes,
            triangles,
            leaves,
        })
    }

    fn tree(&self) -> Option<Tree> {
        let edge = |at| f32_at(self.data, at);
        let words: Vec<u16> = self.data[self.nodes..self.triangles]
            .chunks_exact(2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]))
            .collect();
        let root = Rect {
            x: [edge(4)?, edge(0x10)?],
            z: [edge(0xc)?, edge(0x18)?],
        };
        let mut tree = Tree {
            nodes: vec![Node::Leaf(Vec::new()); words.len()],
            parents: vec![None; words.len()],
            rects: vec![root; words.len()],
        };
        let mut seen = vec![false; words.len()];
        let mut open = vec![(0, 0)];
        while let Some((at, depth)) = open.pop() {
            if depth > DEEPEST_TREE || std::mem::replace(seen.get_mut(at)?, true) {
                return None;
            }
            let word = words[at];
            if word == EMPTY {
                continue;
            }
            if word & LEAF != 0 {
                let leaf = self.data.get(self.leaves + usize::from(word & !LEAF)..)?;
                tree.nodes[at] = Node::Leaf(leaf_ids(leaf)?);
                continue;
            }
            let first = usize::from(word);
            if first + 4 > words.len() {
                return None;
            }
            tree.nodes[at] = Node::Parent(first);
            for part in 0..4 {
                tree.parents[first + part] = Some(at);
                tree.rects[first + part] = tree.rects[at].part(part);
                open.push((first + part, depth + 1));
            }
        }
        Some(tree)
    }

    fn shapes(&self) -> Option<Vec<Shape>> {
        let vertices = u32_at(self.data, 0x28)?;
        self.data[self.triangles..self.triangles + 4 * u32_at(self.data, 0x1c)?]
            .chunks_exact(4)
            .map(|t| {
                let first = usize::from(u16::from_be_bytes([t[0] & 3, t[1]]));
                let corner = |step: usize| {
                    let at = vertices + 16 * (first + step);
                    Some([
                        f32_at(self.data, at)?,
                        f32_at(self.data, at + 4)?,
                        f32_at(self.data, at + 8)?,
                    ])
                };
                let corners = [corner(0)?, corner(t[2].into())?, corner(t[3].into())?];
                let high = corners.iter().map(|c| c[1]).fold(f32::NEG_INFINITY, f32::max);
                let low = corners.iter().map(|c| c[1]).fold(f32::INFINITY, f32::min);
                Some(Shape {
                    corners: corners.map(|c| [c[0].into(), c[2].into()]),
                    height: high - low,
                })
            })
            .collect()
    }

    fn with_tree(&self, tree: &Tree) -> Option<Vec<u8>> {
        let mut out = self.data[..self.nodes].to_vec();
        let mut lists = Vec::new();
        let mut placed = BTreeMap::new();
        for node in &tree.nodes {
            let word = match node {
                Node::Parent(first) => u16::try_from(*first).ok().filter(|w| w & LEAF == 0)?,
                Node::Leaf(ids) if ids.is_empty() => EMPTY,
                Node::Leaf(ids) => {
                    let list = leaf_bytes(ids);
                    let at = *placed.entry(ids).or_insert_with(|| {
                        let at = lists.len();
                        lists.extend(list);
                        at
                    });
                    LEAF | u16::try_from(at)
                        .ok()
                        .filter(|at| at | LEAF != EMPTY && at & LEAF == 0)?
                }
            };
            out.extend(word.to_be_bytes());
        }
        let triangles = u32::try_from(out.len()).ok()?;
        out.extend(&self.data[self.triangles..self.leaves]);
        let leaves = u32::try_from(out.len()).ok()?;
        out.extend(lists);
        out[0x38..0x3c].copy_from_slice(&triangles.to_le_bytes());
        out[0x40..0x44].copy_from_slice(&leaves.to_le_bytes());
        Some(out)
    }
}

impl Tree {
    fn names_only(&self, triangles: usize) -> bool {
        (0..self.nodes.len())
            .filter_map(|at| self.leaf(at))
            .flatten()
            .all(|id| usize::from(*id) < triangles)
    }

    fn leaf(&self, at: usize) -> Option<&Vec<u16>> {
        match &self.nodes[at] {
            Node::Leaf(ids) => Some(ids),
            Node::Parent(_) => None,
        }
    }

    /// The triangles of the four leaves under `at`, when it has four and one leaf can hold them all.
    fn joined(&self, at: usize, shapes: &[Shape]) -> Option<Vec<u16>> {
        let Node::Parent(first) = self.nodes[at] else {
            return None;
        };
        let parts: Option<Vec<_>> = (first..first + 4).map(|part| self.leaf(part)).collect();
        let ids = union(parts?);
        let tall = ids
            .iter()
            .filter(|id| shapes[usize::from(**id)].height > TALL_METRES)
            .count();
        (ids.len() <= MOST_LEAF_TRIANGLES && tall <= MOST_TALL).then_some(ids)
    }

    /// Joins neighbouring leaves, those with the fewest triangles first, until the rebuilt list fits.
    fn join(&mut self, shapes: &[Shape]) {
        let bytes = |ids: &Vec<u16>| if ids.is_empty() { 0 } else { list_bytes(ids.len()) };
        let mut size: usize = (0..self.nodes.len())
            .filter_map(|at| self.leaf(at))
            .map(bytes)
            .sum();
        let mut next: BinaryHeap<_> = (0..self.nodes.len())
            .filter_map(|at| Some(Reverse((self.joined(at, shapes)?.len(), at))))
            .collect();
        while size > FIRST_LOST_START
            && let Some(Reverse((_, at))) = next.pop()
        {
            let (Some(ids), Node::Parent(first)) = (self.joined(at, shapes), &self.nodes[at]) else {
                continue;
            };
            let first = *first;
            for part in first..first + 4 {
                size -= self.leaf(part).map_or(0, bytes);
                self.nodes[part] = Node::Leaf(Vec::new());
            }
            size += bytes(&ids);
            self.nodes[at] = Node::Leaf(ids);
            if let Some(parent) = self.parents[at]
                && let Some(ids) = self.joined(parent, shapes)
            {
                next.push(Reverse((ids.len(), parent)));
            }
        }
    }

    /// Divides each leaf that has more triangles than the game counts. One whose triangles meet in one point
    /// stays as it is.
    fn divide(&mut self, shapes: &[Shape]) {
        let mut tests = 0;
        for at in 0..self.nodes.len() {
            let Some(ids) = self
                .leaf(at)
                .filter(|ids| ids.len() > MOST_LEAF_TRIANGLES)
                .cloned()
            else {
                continue;
            };
            let len = self.nodes.len();
            if !self.divide_leaf(at, shapes, &mut tests) {
                self.nodes.truncate(len);
                self.parents.truncate(len);
                self.rects.truncate(len);
                self.nodes[at] = Node::Leaf(ids);
            }
        }
    }

    fn divide_leaf(&mut self, at: usize, shapes: &[Shape], tests: &mut usize) -> bool {
        let mut open = vec![(at, 0)];
        while let Some((at, depth)) = open.pop() {
            let Some(ids) = self
                .leaf(at)
                .filter(|ids| ids.len() > MOST_LEAF_TRIANGLES)
                .cloned()
            else {
                continue;
            };
            *tests += 4 * ids.len();
            if depth == DEEPEST || *tests > MOST_TESTS || self.nodes.len() >= usize::from(LEAF) {
                return false;
            }
            let first = self.nodes.len();
            for n in 0..4 {
                let rect = self.rects[at].part(n);
                let touching = ids
                    .iter()
                    .copied()
                    .filter(|id| shapes[usize::from(*id)].touches(rect, OVERLAP));
                self.nodes.push(Node::Leaf(touching.collect()));
                self.parents.push(Some(at));
                self.rects.push(rect);
                open.push((first + n, depth + 1));
            }
            self.nodes[at] = Node::Parent(first);
        }
        true
    }

    fn under(&self, at: usize) -> Vec<u16> {
        match &self.nodes[at] {
            Node::Leaf(ids) => ids.clone(),
            Node::Parent(first) => {
                let parts: Vec<_> = (*first..first + 4).map(|part| self.under(part)).collect();
                union(&parts)
            }
        }
    }

    /// Whether every place of the tile still finds each triangle that touches it and that `old` finds there.
    fn finds_all_of(&self, at: usize, old: &Tree, old_at: usize, shapes: &[Shape]) -> bool {
        match (&self.nodes[at], &old.nodes[old_at]) {
            (Node::Parent(a), Node::Parent(b)) => {
                (0..4).all(|n| self.finds_all_of(a + n, old, b + n, shapes))
            }
            (Node::Parent(a), Node::Leaf(_)) => {
                (*a..a + 4).all(|part| self.finds_all_of(part, old, old_at, shapes))
            }
            (Node::Leaf(found), _) => {
                let kept = old.under(old_at);
                let whole = kept.iter().all(|id| found.binary_search(id).is_ok());
                whole
                    || kept
                        .iter()
                        .filter(|id| shapes[usize::from(**id)].touches(self.rects[at], 0.0))
                        .all(|id| found.binary_search(id).is_ok())
            }
        }
    }
}

/// `tile` mended as far as it can be, checked by reading it back; `None` when that doesn't help.
fn mended(name: &str, tile: &[u8]) -> Option<Vec<u8>> {
    let old = Tile::parse(tile)?;
    let (before, shapes) = (old.tree()?, old.shapes()?);
    if !before.names_only(shapes.len()) {
        return None;
    }
    let mut tree = old.tree()?;
    tree.divide(&shapes);
    tree.join(&shapes);
    let out = old.with_tree(&tree)?;
    let new = Tile::parse(&out)?;
    let same = out[..0x38] == tile[..0x38]
        && out[0x3c..0x40] == tile[0x3c..0x40]
        && out[0x44..new.nodes] == tile[0x44..old.nodes]
        && out[new.triangles..new.leaves] == tile[old.triangles..old.leaves];
    let (was, is) = (tile_list(name, tile)?, tile_list(name, &out)?);
    let helps = is.lost == 0 && (was.lost > 0 || is.crowded < was.crowded);
    (same && helps && new.tree()?.finds_all_of(0, &before, 0, &shapes)).then_some(out)
}

/// The JPAK with every tile of `wrong` that can be mended in its place, and the names of those.
pub fn mend(jpak: &[u8], wrong: &[TileList]) -> Option<(Vec<u8>, Vec<String>)> {
    let mut out = jpak.to_vec();
    let mut names = Vec::new();
    for tile in tiles(jpak) {
        // Only a tile the game reads wrong is touched.
        if !wrong.iter().any(|w| w.is_wrong() && w.name == tile.name) {
            continue;
        }
        let Some(new) = mended(&tile.name, tile.data) else {
            continue;
        };
        let size = u32::try_from(new.len()).ok()?;
        out[tile.start..tile.start + tile.data.len()].fill(0);
        let at = if new.len() <= tile.data.len() {
            tile.start
        } else {
            let at = out.len().next_multiple_of(16);
            out.resize(at + new.len(), 0);
            at
        };
        out[at..at + new.len()].copy_from_slice(&new);
        let start = u32::try_from(at).ok()?;
        for (field, value) in [(4, size), (8, start), (12, size)] {
            out[tile.entry + field..tile.entry + field + 4].copy_from_slice(&value.to_le_bytes());
        }
        names.push(tile.name);
    }
    // Packs end on a multiple of 16 bytes.
    out.resize(out.len().next_multiple_of(16), 0);
    (!names.is_empty()).then_some((out, names))
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::collision::tests::jpak;
    use super::super::collision::tiles_to_mend;
    use super::*;

    const SIDE: usize = 32;
    const STEP: f32 = 2.0;

    /// A square of ground of `SIDE` by `SIDE` posts, two triangles between each four, with `list` naming the
    /// triangles of each leaf of a tree divided `depth` times.
    fn ground(depth: usize, list: impl Fn(Rect, &[Shape]) -> Vec<u16>) -> Vec<u8> {
        let far = STEP * (SIDE - 1) as f32;
        let mut triangles: Vec<u8> = Vec::new();
        for row in 0..SIDE - 1 {
            for post in 0..SIDE - 1 {
                let [high, low] = u16::try_from(row * SIDE + post).unwrap().to_be_bytes();
                let (across, side) = (SIDE as u8, (post % 3) as u8);
                triangles.extend([high | side << 2, low, across, across + 1]);
                triangles.extend([high | side << 2, low, across + 1, 1]);
            }
        }
        let mut tile = vec![0; 0x90];
        let vertices = (0..SIDE * SIDE).flat_map(|v| {
            let at = [
                (v % SIDE) as f32 * STEP,
                (v % 7) as f32 * 0.01,
                (v / SIDE) as f32 * STEP,
            ];
            at.into_iter().flat_map(f32::to_le_bytes).chain([0xff; 4])
        });
        tile.extend(vertices);
        for (at, value) in [
            (4, 0.0),
            (8, 0.0),
            (0xc, 0.0),
            (0x10, far),
            (0x14, 0.06),
            (0x18, far),
        ] {
            tile[at..at + 4].copy_from_slice(&f32::to_le_bytes(value));
        }
        let end = u32::try_from(tile.len()).unwrap();
        let count = u32::try_from(triangles.len() / 4).unwrap();
        let fields = [
            (0, 0x20002),
            (0x1c, count),
            (0x20, 1024),
            (0x24, 8),
            (0x28, 0x90),
            (0x30, end),
        ];
        for (at, value) in fields
            .into_iter()
            .chain([(0x38, end + 2), (0x40, end + 2 + 4 * count)])
        {
            tile[at..at + 4].copy_from_slice(&u32::to_le_bytes(value));
        }
        tile.extend(EMPTY.to_be_bytes());
        tile.extend(triangles);
        let bare = Tile::parse(&tile).unwrap();
        let (mut tree, shapes) = (bare.tree().unwrap(), bare.shapes().unwrap());
        let mut open = vec![(0, 0)];
        while let Some((at, deep)) = open.pop() {
            if deep == depth {
                tree.nodes[at] = Node::Leaf(list(tree.rects[at], &shapes));
                continue;
            }
            let first = tree.nodes.len();
            tree.nodes[at] = Node::Parent(first);
            for n in 0..4 {
                tree.nodes.push(Node::Leaf(Vec::new()));
                tree.rects.push(tree.rects[at].part(n));
                open.push((first + n, deep + 1));
            }
        }
        bare.with_tree(&tree).unwrap()
    }

    fn touching(within: f64) -> impl Fn(Rect, &[Shape]) -> Vec<u16> {
        move |rect, shapes| {
            let all = 0..u16::try_from(shapes.len()).unwrap();
            all.filter(|id| shapes[usize::from(*id)].touches(rect, within))
                .collect()
        }
    }

    pub fn over_the_limit() -> Vec<u8> {
        ground(5, touching(1.5))
    }

    /// The triangles the game finds at a place of a tile.
    fn found(tree: &Tree, shapes: &[Shape], x: f32, z: f32) -> Vec<u16> {
        let mut at = 0;
        while let Node::Parent(first) = tree.nodes[at] {
            let mid = (middle(tree.rects[at].x), middle(tree.rects[at].z));
            at = first + usize::from(x >= mid.0) + 2 * usize::from(z < mid.1);
        }
        let place = Rect { x: [x, x], z: [z, z] };
        let ids = tree.leaf(at).unwrap().iter().copied();
        ids.filter(|id| shapes[usize::from(*id)].touches(place, 0.0))
            .collect()
    }

    fn assert_same_ground(old: &[u8], new: &[u8]) {
        let (a, b) = (Tile::parse(old).unwrap(), Tile::parse(new).unwrap());
        assert_eq!(old[0x44..a.nodes], new[0x44..b.nodes], "vertices");
        assert_eq!(
            old[a.triangles..a.leaves],
            new[b.triangles..b.leaves],
            "triangles and materials"
        );
        let (before, after) = (a.tree().unwrap(), b.tree().unwrap());
        let shapes = a.shapes().unwrap();
        for i in 0..62 * 62 {
            let (x, z) = ((i % 62) as f32 + 0.3, (i / 62) as f32 + 0.6);
            let ids = found(&before, &shapes, x, z);
            assert!(!ids.is_empty(), "{x} {z}");
            assert_eq!(ids, found(&after, &shapes, x, z), "{x} {z}");
        }
    }

    #[test]
    fn a_tile_over_the_limit_fits_after_joining_leaves_and_keeps_its_ground() {
        let old = over_the_limit();
        let before = tile_list("qt_00.vcqtc", &old).unwrap();
        assert!(before.lost > 0 && before.crowded == 0, "{before:?}");
        let new = mended("qt_00.vcqtc", &old).unwrap();
        let after = tile_list("qt_00.vcqtc", &new).unwrap();
        assert!(
            (after.lost, after.crowded) == (0, 0) && after.bytes <= FIRST_LOST_START,
            "{after:?}"
        );
        assert!(
            after.bytes > FIRST_LOST_START * 9 / 10,
            "only as many leaves as needed: {after:?}"
        );
        assert_same_ground(&old, &new);
    }

    #[test]
    fn a_leaf_with_too_many_triangles_is_divided_and_keeps_its_ground() {
        let old = ground(1, touching(0.0));
        assert_eq!(tile_list("qt_00.vcqtc", &old).unwrap().crowded, 4);
        let new = mended("qt_00.vcqtc", &old).unwrap();
        let after = tile_list("qt_00.vcqtc", &new).unwrap();
        assert_eq!((after.lost, after.crowded), (0, 0));
        assert_same_ground(&old, &new);
    }

    #[test]
    fn triangles_that_meet_in_one_point_are_left_as_they_are() {
        let mut old = ground(0, touching(0.0));
        let vertices = 0x90;
        for v in 0..SIDE * SIDE {
            old[vertices + 16 * v..vertices + 16 * v + 12].fill(0);
        }
        assert_eq!(mended("qt_00.vcqtc", &old), None);
    }

    #[test]
    fn a_damaged_tile_is_left_as_it_is() {
        let whole = ground(1, touching(0.0));
        for end in [0, 0x20, 0x90, 0x4090, 0x40a0, whole.len() - 1] {
            assert_eq!(mended("qt_00.vcqtc", &whole[..end]), None, "{end}");
        }
        let mut round = whole.clone();
        let nodes = Tile::parse(&whole).unwrap().nodes;
        round[nodes..nodes + 2].fill(0);
        assert_eq!(mended("qt_00.vcqtc", &round), None);
    }

    #[test]
    fn only_the_wrong_tiles_of_a_pack_change() {
        let (fine, large, crowded) = (
            ground(3, touching(0.0)),
            over_the_limit(),
            ground(1, touching(0.0)),
        );
        let mut newer = large.clone();
        newer[0] = 4;
        let pack = jpak(&[
            ("qtsign.vcqtc", newer.clone()),
            ("qt_00.vcqtc", crowded),
            ("qt_01.vcqtc", large),
            ("qt_10.vcqtc", fine.clone()),
        ]);
        let (out, names) = mend(&pack, &tiles_to_mend(&pack)).unwrap();
        assert_eq!(names, ["qt_00.vcqtc", "qt_01.vcqtc"]);
        assert_eq!(out.len() % 16, 0);
        assert!(tiles_to_mend(&out).iter().all(|t| !t.is_wrong()));
        let kept = tiles(&out);
        assert_eq!(kept.len(), 3);
        assert_eq!(kept[2].data, fine);
        assert!(out.windows(newer.len()).any(|w| w == newer));
        assert_eq!(mend(&out, &tiles_to_mend(&out)), None);
    }

    #[test]
    fn a_tile_that_names_a_triangle_it_lacks_is_left_as_it_is() {
        let side = STEP * (SIDE - 1) as f32 / 16.0;
        let old = ground(5, |rect, shapes| {
            let (x, z) = (middle(rect.x), middle(rect.z));
            if x > side || z > side {
                return touching(1.5)(rect, shapes);
            }
            let ids = touching(0.0)(rect, shapes);
            match (x > side / 2.0, z > side / 2.0) {
                (false, false) => union([&ids, &(1000..1300).collect()]),
                (true, false) => union([&ids, &vec![5000]]),
                _ => ids,
            }
        });
        let list = tile_list("qt_00.vcqtc", &old).unwrap();
        assert!(list.lost > 0 && list.crowded == 1, "{list:?}");
        assert_eq!(mended("qt_00.vcqtc", &old), None);
    }

    #[test]
    fn a_tile_divided_too_often_is_left_as_it_is() {
        let large = over_the_limit();
        let bare = Tile::parse(&large).unwrap();
        let mut tree = bare.tree().unwrap();
        let mut at = (0..tree.nodes.len())
            .find(|at| tree.leaf(*at).is_some_and(|ids| !ids.is_empty()))
            .unwrap();
        while tree.nodes.len() + 4 < usize::from(LEAF) {
            let first = tree.nodes.len();
            let leaf = std::mem::replace(&mut tree.nodes[at], Node::Parent(first));
            tree.nodes.push(leaf);
            tree.nodes.extend(vec![Node::Leaf(Vec::new()); 3]);
            at = first;
        }
        let deep = bare.with_tree(&tree).unwrap();
        assert!(tile_list("qt_00.vcqtc", &deep).unwrap().lost > 0);
        assert_eq!(mended("qt_00.vcqtc", &deep), None);
    }

    #[test]
    fn a_leafs_triangles_read_back_as_written() {
        for ids in [vec![0], vec![7, 8, 300], vec![1, 255, 509, 764, 2000]] {
            assert_eq!(leaf_ids(&leaf_bytes(&ids)), Some(ids));
        }
    }

    #[test]
    fn tiles_are_mended_only_when_asked_and_config_json_goes_first() {
        let env = |value: &str| BTreeMap::from([(SWITCH.to_owned(), value.to_owned())]);
        let unset = BTreeMap::new();
        assert!(!asked(&unset, None));
        assert!(!asked(&unset, Some("0")));
        assert!(asked(&unset, Some("1")));
        assert!(asked(&env("1"), Some("0")));
        assert!(!asked(&env("0"), Some("1")));
        assert!(wanted(&env("1")));
    }
}
