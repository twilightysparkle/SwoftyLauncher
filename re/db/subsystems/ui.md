# ui: authored UI formats + packaging + binding runtime (menu edit/add)

Owner: see `subsystems.tsv` (prefix `Ui`).

This lane owns the **format reference**, not a slice of the exe. The full write-up is
[`ui_system.md`](ui_system.md): the `!pkg` binary container, the `.ui`/UIDF node grammar,
`.uidb`/`.uir`, the `.idf` scene-layout resource, the ERP UI archive layout, the view-model
binding runtime, and the recipes to edit or add a widget/box/tile/screen. Since 2026-10-23 it also
states what the engine's loader requires of each node slot (§2.1–2.6), how templates register and
instantiate (§2.9), the eXRef `xref` rule (§5.5) and what a rejection takes down and what `check.rs`
enforces (§8.4); the engine-side data flow behind those facts is in [`vm.md`](vm.md) (`#templates`,
`#tabs`, `#element-init`, `#layout-attach`, `#signals`, `#failures`, `#trace`).

Related exe lanes (functions/globals live there, not here): `vm` (node-class registry, template store
and instantiation, element and behaviour inits, signals, binding,
routes, screen loader), `fe_flow` (flow state machine, container tab builders), `fe_home`
(home tile menu), `fe_tiles` (generic tile builder), `fe_popup`, `fe_input`, `hud`, `assets`
(eaid:// resolution), `career` (the R&D box-grid / pie / upgrade-tile surfaces this reference
cross-references).

Primary sources this reference is distilled from: the launcher's own UI generator
(`/mnt/work/VSC/F1ModManager/packages/core/src/games/f1_25/ui/{node,pages,patch,check,mod}.rs`), the binary
format crates (`packages/formats/src/{pkg,erp}.rs`), and the native runtime loader/binder
(`native/src/core/frontend/{ui,ui_vm}.cpp`).

## Inbox
- 2026-12-01 01:47 mfd-voicecmd: Ui_Append_SelectableRow_DisplayNameTick (0x142f76ad0): V188001 (partial) shows the claim 'resets when it already has more than 9 rows' is wrong. Proposed notes: with no row list yet it calls 0x142f77e00 then 0x142f76150(self, 0); when the page holds 10 rows (child count > 9) it calls 0x142f77e00 and restarts the index at 0. 0x142f77e00 clears nothing: page count p = child count of self+0x70, creates child List<p> (djb2 key), re-points self+0xa8 at voice_commands.command_list.List<p>, self+0x1a0 = p+1. Rows go 10 a page (numbers 1..10), earlier pages keep theirs, no total cap; Game_VoiceCommands_OnCommand walks every page and 0x142f76150 / self+0x1c8 select one. Callers Voice_Build_CommandList (0x142f7d758) and Ui_PitStint_BuildTyreStintRows (0x142f773cf). The voice core (mfd/voicecmd) relies on the paging.
- 2026-12-02 16:09 track-tabs: UILT list input: the UILT constructor 0x153e133e0 defaults handleInput (+0xa6) to 0, and Ui_Process_NodeNavigationInput 0x1442180a0 (slot 13, +0x68) returns before directions, select or back unless the list is activated (+0x9c) and handleInput is set. A list without handleInput gets no up/down and never raises selectedPressed/backPressed; Grand Prix's rounds_list relies on UIKL key listeners (Menu Up/Down -> waypoints, Menu Accept/Back -> raise_command) instead. The stock Time Trial carousel (UILA) sets handleInput true. Mouse: supportMouse exists only on UIBT, UISB, UIL2 and SCRL; no action map names the mouse wheel.
- 2026-12-02 16:09 track-tabs: A renamed copy of a scene can use the stock scene's clips, meshes and material binding (static read, not yet proven in game; swofty_tt_track_pill is the first): every clip (<scene>.idf/<element>?context=animation) and mesh reference in the scene names the stock scene by path, a clip names its own string table, and an eXRef names its material binding (XrefMaterialBinding). The Grand Prix stack's binding custom_track_select_stack.emb doesn't exist in stock either (the stack has no meshes) and the game loads it.
- 2026-12-22 19:12 native-guards: Ui_LayoutTrees_RemoveRoot (0x144166780, proto void (void *walker, void *item)) walks each slot child count as the u8 at slot+9 (0x14416698f), so under a node with n children only the first n%256 subtrees get node+0x1a8 cleared before the buffer is freed, while FlattenNode sets +0x1a8 for all n; the rest write into the freed buffer when released. core ui_root_children_guard.cpp hooks the entry and reads item +0x10/+0x39, walker+0x88[id], node+0x178 (begin +8, end +0x10). The row is core-bound by byte scan now: its newest agree (V12005) is at L1, needs an L2 agree by another agent; proto to be added by the owner.
