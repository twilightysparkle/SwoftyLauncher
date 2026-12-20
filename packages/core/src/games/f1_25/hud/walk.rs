//! The budget of the game's UI tree walk (`0x144167620`, called by the job `0x144344970`).
//!
//! The game flattens a screen's node objects into 16-byte slots (`0x14416ac60`): one slot per node,
//! plus `(n + 4) / 8` more for the child list of a node with four or more children. Children are
//! named by a `u16` slot index, so a flattened tree holds at most 65,536 slots; past that the
//! indices wrap to the start of the tree and the walk never ends. The walk keeps a fixed stack of
//! 256 entries: a node with `n` children pushes itself and its other `n - 1` children, walks the
//! first child at once, and the game aborts (`Ne_FatalAbort`) when a push finds the stack full.
//!
//! Every abort of this walk seen in the field had a tree past 65,536 slots: 66,208 and 66,306 in HUD
//! customisation with one tower on, 73,903 (an `EGO_UI` block of 0x120af0 bytes) at race start with
//! three towers on one board, when every record's root sat in one shared host scene instanced once
//! for the stock board and once per record. Each screen record now has a host scene of its own (the
//! cap with only that record's root and editor copy), so a board holds the bare cap once and each
//! record's own host once ([`Board`]): its cost grows with the records' sum, not with the records'
//! count times their sum. Another addon's copy of the board's scenes adds its own nodes, and every
//! further instance of the cap in it holds the whole cap again: Project Halo 0.3.0 instances its
//! 6,571-slot tower twice in the standings table, and HUD customisation aborted with a tree of 66,895
//! slots (an `EGO_UI` block of 0x1054f0 bytes) beside TV Timing Tower 0.26.1 when the estimate counted
//! the tower once. HUD customisation lays out the rest of the HUD in the same tree as the board and
//! holds the board once: its aborts' trees held 44,235 to 48,001 slots beside the board, more with
//! more of other addons' HUD elements and HUD slots, and two of them were smaller than three boards
//! alone. The most was beside F1 Broadcast Overlay's 26 HUD slots, SWOFTY 2011, F1 1990 and Broadcast
//! Eras, which aborted with trees of 66,877 and 67,052 slots (`EGO_UI` blocks of 0x1053d0 and 0x105ec0
//! bytes) when three boards and 816 slots said 57,969. Stacks do not add up: a record's root is walked
//! with only its later siblings waiting, so each record keeps its own.

use swofty_formats::pkg::Node;

/// Slots of one flattened tree (`u16` child indices).
pub const SLOT_LIMIT: usize = 0x1_0000;
/// Entries of the walk's stack.
pub const STACK_LIMIT: usize = 0x100;
/// Slots of the race HUD's tree beside the standings board, rounded up: the race-start abort's tree
/// held 73,903 slots around a board of four instances of one 14,101-slot shared host scene.
pub const RACE_REST: usize = 17_500;
/// Slots of the HUD customisation tree beside the standings board, rounded up: the trees of its aborts
/// held 66,306, 66,895, 75,267, 66,877 and 67,052 slots around boards of 21,830, 22,660, 28,559 and
/// twice 19,051, so 44,476, 44,235, 46,708, 47,826 and 48,001 beside the board.
pub const EDITOR_REST: usize = 48_500;
/// The most bytes of one `!pkg` UI file the game can address: a chunk reference keeps 23 bits of
/// offset (`ui_system.md` section 11.4), so a file past 8 MiB wraps to its own start. Field logs show
/// boots stopping on the health warning screen with composed HUD template files past this size
/// (8,760,000 bytes of `hud_dynamic_templates.ui` on the box's repro); that this size is what the game
/// waits on is a reading of those logs and the 23-bit reference, not a traced fault.
pub const PKG_LIMIT: usize = 0x80_0000;

/// What a subtree costs the walk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cost {
    pub nodes: usize,
    pub slots: usize,
    /// The most stack entries the subtree holds at once, walked from an empty stack.
    pub stack: usize,
    /// The largest child count of one node.
    pub widest: usize,
}

/// Slots a node with `children` children takes by itself.
pub fn own_slots(children: usize) -> usize {
    if children < 4 { 1 } else { 1 + (children + 4) / 8 }
}

/// Whether a node with `children` children can be walked with `held` entries on the stack.
pub fn fits(held: usize, children: usize) -> bool {
    held + children <= STACK_LIMIT
}

fn kids(e: &Node) -> impl Iterator<Item = &Node> {
    e.as_obj()
        .and_then(|o| o.get("children"))
        .and_then(Node::as_arr)
        .into_iter()
        .flat_map(|a| a.items.iter().filter(|c| c.as_obj().is_some()))
}

impl Cost {
    /// A node whose children cost `children`, in the scene's order.
    pub fn of(children: &[Cost]) -> Cost {
        let n = children.len();
        let mut out = Cost {
            nodes: 1,
            slots: own_slots(n),
            stack: n,
            widest: n,
        };
        for (i, c) in children.iter().enumerate() {
            out.nodes += c.nodes;
            out.slots += c.slots;
            out.widest = out.widest.max(c.widest);
            if c.stack > 0 {
                out.stack = out.stack.max(n - i + c.stack);
            }
        }
        out
    }
}

/// One screen's board: the stock instance of the bare cap (`cap` slots) and one instance of each of
/// the `records` screen records' own host scenes, `hosts` slots between them (each host holds the cap
/// and its record's root and editor copy), and the `tower` slots other addons' copies of the board's
/// scenes add: their nodes beyond the game's copy and the cap again for each further instance of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Board {
    pub cap: usize,
    pub hosts: usize,
    pub records: usize,
    pub tower: usize,
}

impl Board {
    pub fn instances(&self) -> usize {
        1 + self.records
    }

    pub fn slots(&self) -> usize {
        self.cap + self.hosts + self.tower
    }

    /// The slots of the tree of the screen that shows the board.
    pub fn tree(&self) -> usize {
        self.slots() + RACE_REST
    }

    /// The slots of the HUD customisation tree.
    pub fn editor(&self) -> usize {
        self.slots() + EDITOR_REST
    }

    /// Whether the screen that shows the board is past the slot limit, where the game aborts.
    pub fn over(&self) -> bool {
        self.tree() > SLOT_LIMIT
    }

    pub fn editor_over(&self) -> bool {
        self.editor() > SLOT_LIMIT
    }

    /// The board without one addon's records: `slots` of their host scenes and `here` of the records
    /// on the screen.
    pub fn without(&self, slots: usize, here: usize) -> Board {
        Board {
            hosts: self.hosts.saturating_sub(slots),
            records: self.records.saturating_sub(here),
            ..*self
        }
    }

    /// The board without what other addons' copies of its scenes add.
    pub fn without_tower(&self) -> Board {
        Board { tower: 0, ..*self }
    }
}

/// The cost of the scene element `e` and everything under it.
pub fn cost(e: &Node) -> Cost {
    let children: Vec<Cost> = kids(e).map(cost).collect();
    Cost::of(&children)
}

/// The build lines for the record `pfx` of `addon`, whose live root costs `live` and whose editor
/// copy costs `preview` in the host scene.
pub fn lines(addon: &str, pfx: &str, live: Cost, preview: Cost) -> Vec<String> {
    let stack = live.stack.max(preview.stack);
    let mut out = vec![format!(
        "{pfx}: {addon} adds {} nodes to its own host scene ({} walk slots, {} in the editor copy; walk stack {stack} of {STACK_LIMIT})",
        live.nodes + preview.nodes,
        live.slots + preview.slots,
        preview.slots,
    )];
    if stack > STACK_LIMIT {
        out.push(format!(
            "warning: {pfx}: {addon} is past the game's UI walk stack ({stack} of {STACK_LIMIT}); the game aborts on a screen that shows it"
        ));
    }
    out
}

/// The build line for the board of `screen`; the standings line also counts HUD customisation's tree.
pub fn board_line(screen: &str, b: Board) -> String {
    let hosts = format!(
        "{} record host scene{} ({} walk slots)",
        b.records,
        if b.records == 1 { "" } else { "s" },
        b.hosts
    );
    let held = match b.tower {
        0 => format!("the bare cap ({} walk slots) and {hosts}", b.cap),
        t => format!(
            "the cap ({} walk slots), {hosts} and {t} walk slots of other addons' copies of its scenes",
            b.cap
        ),
    };
    let mut line = format!(
        "screen {screen}: the board holds {held}, {} in all; the screen's UI tree about {} of the {SLOT_LIMIT} slots it can index",
        b.slots(),
        b.tree()
    );
    if screen == "standings" {
        line.push_str(&format!(
            "; HUD customisation's tree about {} (the board and about {EDITOR_REST} slots of the rest of the HUD)",
            b.editor()
        ));
    }
    line
}

/// HUD customisation's tree past the slot limit: the addons with a record on the standings, and
/// the ones whose removal alone brings the tree back inside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorOver {
    pub addons: Vec<String>,
    pub off: Vec<String>,
    pub board: Board,
}

impl EditorOver {
    /// The warning with the addons whose archive changes to the board's scenes put `tower` there:
    /// each is on the board, and one to turn off when the tree fits without the tower.
    pub fn with_towers(mut self, towers: &[String]) -> EditorOver {
        if self.board.tower == 0 {
            return self;
        }
        let fits = !self.board.without_tower().editor_over();
        for a in towers {
            if !self.addons.contains(a) {
                self.addons.push(a.clone());
            }
            if fits && !self.off.contains(a) {
                self.off.push(a.clone());
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAF: Cost = Cost {
        nodes: 1,
        slots: 1,
        stack: 0,
        widest: 0,
    };

    fn wide(n: usize, child: Cost) -> Cost {
        Cost::of(&vec![child; n])
    }

    #[test]
    fn a_child_list_spills_into_more_slots_from_four_children() {
        assert_eq!([0, 3, 4, 11, 12, 26, 59].map(own_slots), [1, 1, 2, 2, 3, 4, 8]);
    }

    #[test]
    fn the_stack_holds_the_node_and_its_waiting_siblings_on_the_way_down() {
        assert_eq!(wide(26, LEAF).stack, 26);
        let chain = Cost::of(&[Cost::of(&[LEAF])]);
        assert_eq!(chain.stack, 2);
        // the last child is walked with only its parent's entry left
        assert_eq!(Cost::of(&[LEAF, LEAF, wide(5, LEAF)]).stack, 6);
        assert_eq!(Cost::of(&[wide(5, LEAF), LEAF, LEAF]).stack, 8);
    }

    /// Both field reports: a node with 26 children, each a node with one child (two slots apart),
    /// met the stack with 236 entries held, and the push of the 20th entry found it full.
    #[test]
    fn the_reported_abort_is_a_26_child_node_on_a_stack_of_236() {
        let node = wide(26, Cost::of(&[LEAF]));
        assert_eq!(node.slots, 4 + 26 * 2);
        assert_eq!(node.stack, 27);
        assert!(!fits(236, node.widest));
        assert!(fits(236, 20) && !fits(236, 21));
        assert!(fits(229, node.stack));
    }

    const CAP: usize = 8;
    const S10: usize = 2291;
    const S11: usize = 2292;
    const TVTT: usize = 9510;

    /// The board of records whose roots and editor copies take `own` walk slots each, every one in a
    /// host scene of its own beside a copy of the cap.
    fn board(own: &[usize]) -> Board {
        Board {
            cap: CAP,
            hosts: own.iter().map(|o| CAP + o).sum(),
            records: own.len(),
            tower: 0,
        }
    }

    /// The same board when every record sat in one shared host scene, instanced once for the stock
    /// board and once per record.
    fn shared(own: &[usize]) -> usize {
        (1 + own.len()) * (CAP + own.iter().sum::<usize>())
    }

    /// TV Timing Tower 0.7.2 as composed: 24 rows of 403 nodes (443 slots), 10,907 slots in its host
    /// scene beside the cap's 8. Instanced twice, the shared host made a 21,830-slot board, and HUD
    /// customisation aborted with a tree of 66,306 slots; its own host keeps it inside.
    #[test]
    fn the_reported_tower_fits_the_race_and_hud_customisation() {
        let row = Cost {
            nodes: 403,
            slots: 443,
            stack: 61,
            widest: 59,
        };
        let rows = wide(24, row);
        assert_eq!((rows.nodes, rows.slots, rows.stack), (9673, 10636, 85));
        let live = Cost {
            nodes: 9827,
            slots: 10806,
            stack: 88,
            widest: 59,
        };
        let preview = Cost {
            nodes: 97,
            slots: 101,
            stack: 14,
            widest: 5,
        };
        let out = lines("pablo.tv-timing-tower", "tvtt", live, preview);
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(
            out[0].contains("own host scene (10907 walk slots, 101 in the editor copy"),
            "{out:?}"
        );
        assert_eq!(shared(&[10907]), 21830);
        assert!(shared(&[10907]) + EDITOR_REST >= 66306);
        let b = board(&[10907]);
        assert_eq!((b.slots(), b.editor()), (10923, 59423));
        assert!(!b.over() && !b.editor_over());
        let line = board_line("standings", b);
        assert!(
            line.contains(
                "the bare cap (8 walk slots) and 1 record host scene (10915 walk slots), 10923 in all"
            ),
            "{line}"
        );
        assert!(
            line.ends_with(
                "; HUD customisation's tree about 59423 (the board and about 48500 slots of the rest of the HUD)"
            ),
            "{line}"
        );
        assert!(!board_line("replay", b).contains("HUD customisation"));
    }

    /// SWOFTY 2010 1.0.1, SWOFTY 2011 1.0.4 and TV Timing Tower 0.26.1 on the standings, with the
    /// walk slots their build lines list. In one shared host scene they took the race-start tree to
    /// 73,904 slots (the field's abort held 73,903); each in its own host, the board costs their sum
    /// and the race and HUD customisation both fit.
    #[test]
    fn three_towers_on_one_board_fit_with_a_host_scene_each() {
        let own = [S10, S11, TVTT];
        assert_eq!(shared(&own) + RACE_REST, 73904);
        let b = board(&own);
        assert_eq!(
            (b.instances(), b.hosts, b.slots(), b.tree(), b.editor()),
            (4, 14117, 14125, 31625, 62625)
        );
        assert!(!b.over() && !b.editor_over());
        assert!(
            board_line("standings", b).contains(
                "the bare cap (8 walk slots) and 3 record host scenes (14117 walk slots), 14125 in all"
            ),
            "{}",
            board_line("standings", b)
        );
    }

    #[test]
    fn the_season_towers_cost_their_sum() {
        let seasons = board(&[S10, S11]);
        assert_eq!(shared(&[S10, S11]), 13773);
        assert_eq!((seasons.slots(), seasons.tree()), (4607, 22107));
        assert!(!seasons.over() && !seasons.editor_over());
        let third = board(&[S10, S11, 2708]);
        assert_eq!(shared(&[S10, S11, 2708]), 29196);
        assert!(shared(&[S10, S11, 2708]) + EDITOR_REST > SLOT_LIMIT);
        assert_eq!(third.editor(), 55823);
        assert!(!third.editor_over());
    }

    /// Six towers the size of TV Timing Tower's: their own hosts alone take the race tree past the
    /// limit, and turning any one of them off brings it back inside.
    #[test]
    fn a_board_whose_own_hosts_are_too_big_is_still_over() {
        let own = [TVTT; 6];
        let b = board(&own);
        assert_eq!((b.slots(), b.tree()), (57116, 74616));
        assert!(b.over() && b.editor_over());
        let five = b.without(CAP + TVTT, 1);
        assert_eq!(five, board(&[TVTT; 5]));
        assert!(!five.over() && five.editor_over());
    }

    const HALO: usize = 6571;
    const TVTT_26: usize = 9518;

    /// Project Halo 0.3.0 and TV Timing Tower 0.26.1 on one standings board: Halo's copy of the
    /// standings table instances its 6,571-slot tower as the cap twice (the stock cap reference and
    /// its own `tt_host`), and TV Timing Tower's own host takes 9,518. Counted once, the tower left
    /// HUD customisation inside the limit and Play gave no warning; the game aborted opening it with a
    /// tree of 66,895 slots. Counted twice the tree is past the limit, and turning either addon off
    /// brings it back inside (the abort's `EGO_UI` block was 0x1054f0 bytes).
    #[test]
    fn a_tower_its_table_instances_twice_counts_twice() {
        let once = Board {
            cap: HALO,
            hosts: TVTT_26,
            records: 1,
            tower: 0,
        };
        assert_eq!(once.editor(), 64_589);
        assert!(!once.editor_over());
        let b = Board { tower: HALO, ..once };
        assert_eq!((b.slots(), b.tree(), b.editor()), (22_660, 40_160, 71_160));
        assert!(!b.over() && b.editor_over());
        assert!(b.editor() >= 0x1054f0 / 16);
        assert_eq!(b.without(TVTT_26, 1).editor(), 61_642);
        assert_eq!(b.without_tower(), once);
        let line = board_line("standings", b);
        assert!(
            line.contains(
                "the board holds the cap (6571 walk slots), 1 record host scene (9518 walk slots) and 6571 walk slots of other addons' copies of its scenes, 22660 in all"
            ),
            "{line}"
        );
        assert!(
            line.ends_with(
                "; HUD customisation's tree about 71160 (the board and about 48500 slots of the rest of the HUD)"
            ),
            "{line}"
        );

        let over = EditorOver {
            addons: vec!["pablo.tv-timing-tower".into()],
            off: vec!["pablo.tv-timing-tower".into()],
            board: b,
        };
        let named = over.clone().with_towers(&["nick.f1-2026-halo".into()]);
        assert_eq!(named.addons, ["pablo.tv-timing-tower", "nick.f1-2026-halo"]);
        assert_eq!(named.off, ["pablo.tv-timing-tower", "nick.f1-2026-halo"]);
        let big = EditorOver {
            board: Board {
                hosts: 3 * TVTT_26,
                records: 3,
                ..b
            },
            off: vec![],
            ..over.clone()
        };
        let still = big.with_towers(&["nick.f1-2026-halo".into()]);
        assert_eq!(still.addons, ["pablo.tv-timing-tower", "nick.f1-2026-halo"]);
        assert!(still.off.is_empty());
        let plain = EditorOver {
            board: once,
            ..over.clone()
        };
        assert_eq!(plain.clone().with_towers(&["nick.f1-2026-halo".into()]), plain);
    }

    const FBO: usize = 2;
    const S90: usize = 2708;
    const ERAS: usize = 7012;

    /// The two 1.12.40 aborts, one profile in one room: F1 Broadcast Overlay, SWOFTY 2011 and F1 1990
    /// on the standings with the walk slots their build lines list, beside Broadcast Eras, whose copy
    /// of the table instances its 7,012-slot tower as the cap twice. Three boards and 816 slots said
    /// about 57,969 and Play gave no warning; the game aborted opening HUD customisation with trees of
    /// 66,877 and 67,052 slots (`EGO_UI` blocks of 0x1053d0 and 0x105ec0 bytes), 47,826 and 48,001
    /// beside the board. The board and the rest of the HUD cover both, and turning SWOFTY 2011, F1 1990
    /// or Broadcast Eras off brings the tree back inside.
    #[test]
    fn broadcast_eras_beside_three_records_is_past_hud_customisation() {
        let b = Board {
            cap: ERAS,
            hosts: (CAP + FBO) + (CAP + S11) + (CAP + S90),
            records: 3,
            tower: ERAS + 1,
        };
        assert_eq!((b.hosts, b.slots(), b.tree()), (5026, 19_051, 36_551));
        assert_eq!(3 * b.slots() + 816, 57_969);
        let aborts: [(usize, usize); 2] = [(0x1053d0, 66_877), (0x105ec0, 67_052)];
        for (block, tree) in aborts {
            assert_eq!(block / 16, tree);
            assert!(tree - b.slots() <= EDITOR_REST, "{tree}");
            assert!(b.editor() >= tree, "{tree}");
        }
        assert_eq!(b.editor(), 67_551);
        assert!(!b.over() && b.editor_over());
        assert!(b.without(CAP + FBO, 1).editor_over());
        assert!(!b.without(CAP + S11, 1).editor_over());
        assert!(!b.without(CAP + S90, 1).editor_over());
        let line = board_line("standings", b);
        assert!(
            line.starts_with(
                "screen standings: the board holds the cap (7012 walk slots), 3 record host scenes (5026 walk slots) and 7013 walk slots of other addons' copies of its scenes, 19051 in all; the screen's UI tree about 36551 of the 65536 slots it can index"
            ),
            "{line}"
        );
        assert!(
            line.ends_with(
                "; HUD customisation's tree about 67551 (the board and about 48500 slots of the rest of the HUD)"
            ),
            "{line}"
        );
        let over = EditorOver {
            addons: vec!["fbo".into(), "s11".into(), "s90".into()],
            off: vec!["s11".into(), "s90".into()],
            board: b,
        };
        let named = over.with_towers(&["eras".into()]);
        assert_eq!(named.addons, ["fbo", "s11", "s90", "eras"]);
        assert_eq!(named.off, ["s11", "s90", "eras"]);
    }

    /// Every HUD customisation abort with a known board: TV Timing Tower 0.7.2 in a shared host, the
    /// Project Halo pair, the 1.12.40 profile while TV Timing Tower was still on (Play warned), and the
    /// two without it. Two of the trees are smaller than three boards alone, so the editor holds the
    /// board once; what it holds beside the board grows with other addons' HUD elements and HUD slots,
    /// from 44,235 beside two towers to 48,001 beside Broadcast Eras and F1 Broadcast Overlay.
    #[test]
    fn hud_customisation_holds_the_board_once_beside_the_rest_of_the_hud() {
        let aborts: [(usize, usize); 5] = [
            (21_830, 66_306),
            (22_660, 0x1054f0 / 16),
            (28_559, 0x126030 / 16),
            (19_051, 0x1053d0 / 16),
            (19_051, 0x105ec0 / 16),
        ];
        let rest: Vec<usize> = aborts.iter().map(|(board, tree)| tree - board).collect();
        assert_eq!(rest, [44_476, 44_235, 46_708, 47_826, 48_001]);
        assert!(rest.iter().all(|r| *r <= EDITOR_REST));
        for (board, tree) in &aborts[1..3] {
            assert!(3 * board > *tree, "{board}");
        }
        for (board, tree) in aborts {
            let b = Board {
                cap: board,
                hosts: 0,
                records: 0,
                tower: 0,
            };
            assert!(b.editor_over() && b.editor() >= tree, "{board}");
        }
    }

    /// The three roots of the race-start abort as siblings: their stacks of 62, 62 and 129 do not add
    /// up to 253, the last is walked with one entry waiting.
    #[test]
    fn sibling_records_keep_their_own_walk_stack() {
        let root = |stack| Cost {
            nodes: 1,
            slots: 1,
            stack,
            widest: 0,
        };
        assert_eq!(Cost::of(&[root(62), root(62), root(129)]).stack, 130);
        assert_eq!(Cost::of(&[root(129), root(62), root(62)]).stack, 132);
    }

    #[test]
    fn a_record_past_the_walk_stack_gets_a_warning_that_names_it() {
        let deep = wide(200, wide(60, LEAF));
        assert!(deep.stack > STACK_LIMIT);
        let out = lines("a.b", "ab", deep, LEAF);
        assert_eq!(out.len(), 2);
        assert!(out[1].starts_with("warning: ab: a.b is past"), "{out:?}");
        let big = wide(100, wide(100, wide(4, LEAF)));
        assert!(big.stack <= STACK_LIMIT);
        assert_eq!(lines("a.b", "ab", big, LEAF).len(), 1);
        assert!(board(&[big.slots]).over());
    }
}
