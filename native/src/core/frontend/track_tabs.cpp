#include "core/frontend/track_tabs.hpp"

#include "core/frontend/node_ref_logic.hpp"
#include "core/frontend/track_tabs_logic.hpp"
#include "core/guards/skips.hpp"
#include "core/runtime/resolve.hpp"
#include "core/runtime/runtime.hpp"

#include <swofty/game.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdio>
#include <string>
#include <vector>

// The Time Trial track select's Base / Addon tabs (track_tabs_logic.hpp). The track select guard wraps the screen's
// command handler (Trk_TimeTrialTrackSelectVm_OnCommandRaised 0x141f28410, which returns without writing anything for
// a command it doesn't know) and hands this module every command first. The view model's root node is vm+0x10; the
// stock activation (Game_TrackSelectVM_OnScreenActivated 0x141f276b0) empties and refills its list track_list with
// one reference node per track record, named by the record's track code
// (Trk_SettingsSelectTrackTabVm_BuildGroupItemNodes_B 0x14385cbf0). On each tab command the module empties the list
// track_tab_list (Vm_Node_Clear, which takes the node's handle at +8) and adds a reference to each track_list entry of
// the tab under the entry's track code, then points selected_track at the selected track's row (else the first row),
// which the screen's list reads its cursor from. The game follows a reference chain to its end
// (Game_BaseGameModeSetupDataContract_UpdateSelectedTrackContextual 0x143852b40 walks up to 98 hops before it reads
// track_file_name), so a row that refers to a track_list entry selects that entry's track. track_tabs holds one bool
// per tab for the tab bar and selected_track_tab points at the current one; the bools track_tab_addon and
// track_tab_empty drive the empty state.
//
// The Grand Prix track select (Trk_GrandPrixTrackSelectVm, root vm+0x10 too) keeps its full track_list (one reference
// per track record, to the record's track node, record+0x2c0) when the calendar is the player's own (vm+0x939 set,
// vm+0x938 clear; any other calendar keeps every track and the tab bar stays hidden). Each child of its rounds list
// holds selected_track, which the game points at the track node (Ui_TrackSetRow_SetModeState 0x141c09f70), and
// track_list, a reference to the full list that the round's track toggle steps through. After every rounds refresh
// (Trk_GrandPrixTrackSelectVm_RefreshTrackList 0x141c05600, which rebuilds the rounds) and on each tab command, the
// module fills one list per round, track_tab_round_<n> under the root, with references to the tab's track_list
// entries plus the round's own track, and points the round's track_list at it. A round whose selection is one of
// those references gets its selected_track pointed back at the track node, so the toggle finds it in the new list
// (Career_Ui_FindChildIndex 0x14420b270 matches a list entry or its chain end) and the game's reads, which follow the
// chain (Trk_ForEachRoundByTrackFileName 0x141c068f0 through Vm_Resolve_RegistryNode, selected_track_changed in
// 0x141c06dc0), get the same track. track_tab_ready shows the tab bar once a fill ran.

namespace frontend::track_tabs {

namespace {

namespace mem = swofty::mem;
namespace trk = swofty_core::apply::tracks;
namespace game = swofty::game;

constexpr size_t VM_ROOT = 0x10, NODE_NAME = 0x20, LIST_BEGIN = 0x40, LIST_END = 0x48, MAX_ENTRIES = 512;
constexpr size_t GP_ONLINE = 0x938, GP_CUSTOM = 0x939, NODE_BINDING = 0x58, VT_IS_REF = 0x30, VT_NEXT = 0x38;
constexpr size_t MAX_ROUNDS = 64;
constexpr int LOG_FIRST = 12, MAX_HOPS = 98;

using IsRef_t = bool(void *node, void *empty);
using Next_t = void **(void *binding);

struct Calls {
    uintptr_t set_ref = 0, list_child = 0, clear = 0, set_bool = 0, release = 0, registry = 0, empty = 0, resolve = 0;
};

constinit Calls calls{};
constinit std::atomic<bool> ready{false}, gp_ready{false};
constinit std::atomic<void *> built_vm{nullptr}, gp_vm{nullptr};
constinit std::atomic<uint8_t> shown_tab{0}, gp_tab{0};
constinit std::atomic<size_t> shown_rows{0};
constinit std::atomic<uint64_t> gp_fills{0};
constinit swofty_core::guards::LogFirst<LOG_FIRST> lines, diag_lines, refused_lines, gp_lines;

void *registry() { return calls.registry ? *reinterpret_cast<void **>(calls.registry) : nullptr; }

uint8_t *list_node(void *reg, uint8_t *root, uint32_t hash)
{
    uint64_t key = hash;
    void **h = reinterpret_cast<game::Vm_GetOrCreate_ListChild_t *>(calls.list_child)(reg, root + 8,
                                                                                      reinterpret_cast<const uint32_t *>(&key));
    if (!h || h == reinterpret_cast<void **>(calls.empty) || !*h)
        return nullptr;
    return static_cast<uint8_t *>(*h);
}

bool entries_of(uint8_t *list, std::vector<uint8_t *> &nodes, std::vector<uint32_t> &names)
{
    uintptr_t begin = 0, end = 0;
    if (!mem::read(reinterpret_cast<uintptr_t>(list + LIST_BEGIN), begin) ||
        !mem::read(reinterpret_cast<uintptr_t>(list + LIST_END), end))
        return false;
    if (!begin || end < begin || (end - begin) % 8 || (end - begin) / 8 > MAX_ENTRIES)
        return begin == 0 && end == 0;
    for (uintptr_t at = begin; at < end; at += 8) {
        uintptr_t node = 0;
        uint32_t name = 0;
        if (!mem::read(at, node) || !node || !mem::read(node + NODE_NAME, name))
            return false;
        nodes.push_back(reinterpret_cast<uint8_t *>(node));
        names.push_back(name);
    }
    return true;
}

bool add_ref(void *reg, uint8_t *parent, const char *name, uint8_t *target)
{
    void *slot = target;
    int r = node_ref::bind(
        &slot, reinterpret_cast<void **>(calls.empty),
        [&](void *handle) { return reinterpret_cast<game::Vm_Set_NodeRef_t *>(calls.set_ref)(reg, parent + 8, name, handle, 1); },
        [&](void *released) { reinterpret_cast<game::Vm_Release_Node_t *>(calls.release)(reg, released); });
    return r == node_ref::OK;
}

void set_bool(void *reg, uint8_t *parent, const char *name, bool value)
{
    uint8_t v = value ? 1 : 0;
    reinterpret_cast<game::Vm_Set_Bool_t *>(calls.set_bool)(reg, parent + 8, name, &v, 1);
}

void diagnose(const std::vector<uint8_t *> &nodes)
{
    for (size_t i = 0; i < nodes.size() && i < 3; i++) {
        uintptr_t vt = 0, self = 0, binding = 0, value = 0;
        uint32_t name = 0;
        auto n = reinterpret_cast<uintptr_t>(nodes[i]);
        mem::read(n, vt);
        mem::read(n + 8, self);
        mem::read(n + NODE_NAME, name);
        if (mem::read(n + 0x58, binding) && binding)
            mem::read(binding + 8, value);
        if (auto line = diag_lines.note())
            swofty::log("[tracks] track tabs: track_list[%zu] node %p vt %p self %p name %08x binding %p value %p%s", i,
                        (void *)n, (void *)vt, (void *)self, name, (void *)binding, (void *)value, line.tail);
    }
}

// The child `name` of `parent` (Vm_Resolve_RegistryNode, which takes a dotted path below the node's handle).
uint8_t *child(void *reg, uint8_t *parent, const char *name)
{
    auto **h =
        static_cast<void **>(reinterpret_cast<game::Vm_Resolve_RegistryNode_t *>(calls.resolve)(reg, name, parent + 8, nullptr));
    if (!h || h == reinterpret_cast<void **>(calls.empty) || !*h)
        return nullptr;
    return static_cast<uint8_t *>(*h);
}

// The node the reference `n` points at; null when `n` is no reference or points at nothing. One hop of the game's
// chain walk (Game_BaseGameModeSetupDataContract_UpdateSelectedTrackContextual 0x143852b40): vt+0x30 says the node is
// a reference, vt+0x38 of its binding (+0x58) gives the next node's handle.
uint8_t *next_of(uint8_t *n)
{
    uintptr_t vt = 0, is_ref = 0, binding = 0, binding_vt = 0, next = 0;
    if (!n || !mem::read(reinterpret_cast<uintptr_t>(n), vt) || !mem::read(vt + VT_IS_REF, is_ref) || !is_ref ||
        !reinterpret_cast<IsRef_t *>(is_ref)(n, reinterpret_cast<void *>(calls.empty)))
        return nullptr;
    if (!mem::read(reinterpret_cast<uintptr_t>(n) + NODE_BINDING, binding) || !binding || !mem::read(binding, binding_vt) ||
        !mem::read(binding_vt + VT_NEXT, next) || !next)
        return nullptr;
    void **slot = reinterpret_cast<Next_t *>(next)(reinterpret_cast<void *>(binding));
    return slot && *slot ? static_cast<uint8_t *>(*slot) : nullptr;
}

// The node a reference chain from `n` ends on, at most MAX_HOPS hops as the game walks it; null past that.
uint8_t *chain_end(uint8_t *n)
{
    for (int hop = 0; n && hop < MAX_HOPS; hop++) {
        uint8_t *next = next_of(n);
        if (!next)
            return n;
        n = next;
    }
    return nullptr;
}

// The tab bar's state under `root`: both tabs on track_tabs, selected_track_tab on `tab`, and the empty state's bools.
void show_tab(void *reg, uint8_t *root, uint8_t *tabs, Tab tab, bool empty)
{
    std::vector<uint8_t *> tab_nodes;
    std::vector<uint32_t> tab_names;
    for (const char *t : TAB_NODES)
        set_bool(reg, tabs, t, true);
    if (entries_of(tabs, tab_nodes, tab_names) && tab_nodes.size() >= 2)
        add_ref(reg, root, SELECTED_TAB, tab_nodes[tab == Tab::addon ? 1 : 0]);
    set_bool(reg, root, ADDON_SHOWN, tab == Tab::addon);
    set_bool(reg, root, EMPTY, empty);
}

std::string row_name(const trk::Base &base, uint32_t hash)
{
    for (const auto &t : base.tracks)
        if (djb2(t.code) == hash)
            return t.code;
    char name[16];
    snprintf(name, sizeof name, "track_%08x", hash);
    return name;
}

bool fill(void *vm, Tab tab, Command why)
{
    void *reg = registry();
    uint8_t *root = nullptr;
    if (!reg || !mem::read(reinterpret_cast<uintptr_t>(vm) + VM_ROOT, root) || !root)
        return false;
    uint8_t *tracks = list_node(reg, root, TRACK_LIST), *rows = list_node(reg, root, ROWS);
    uint8_t *tabs = list_node(reg, root, TABS);
    std::vector<uint8_t *> nodes;
    std::vector<uint32_t> names;
    if (!tracks || !rows || !tabs || !entries_of(tracks, nodes, names)) {
        if (auto line = lines.note())
            swofty::log("[tracks] track tabs: the view model's %s list could not be read; the tabs show nothing%s",
                        !tracks ? "track_list"
                        : !rows ? "track_tab_list"
                        : !tabs ? "track_tabs"
                                : "track_list",
                        line.tail);
        return false;
    }
    if (why == Command::refresh)
        diagnose(nodes);
    const trk::Base &base = trk::base();
    std::vector<size_t> picked = rows_of(base, names, tab);
    std::string looked = runtime::track_select_looked_up();
    size_t at = selected_row(names, picked, djb2(looked));
    reinterpret_cast<game::Vm_Node_Clear_t *>(calls.clear)(nullptr, rows + 8);
    size_t added = 0;
    for (size_t i : picked) {
        std::string name = row_name(base, names[i]);
        if (add_ref(reg, rows, name.c_str(), nodes[i]))
            added++;
    }
    std::vector<uint8_t *> row_nodes;
    std::vector<uint32_t> row_names;
    entries_of(rows, row_nodes, row_names);
    uint8_t *row = nullptr;
    for (size_t k = 0; k < row_nodes.size(); k++)
        if (k == (at < row_nodes.size() ? at : 0))
            row = row_nodes[k];
    if (row)
        add_ref(reg, root, SELECTED_TRACK, row);
    show_tab(reg, root, tabs, tab, added == 0);
    built_vm = vm;
    shown_tab = uint8_t(tab);
    shown_rows = added;
    if (auto line = lines.note())
        swofty::log("[tracks] track tabs: %s tab, %zu of %zu track(s)%s%s%s", tab_name(tab), added, names.size(),
                    row ? ", selection on row " : (added ? ", no selection" : " (empty)"),
                    row ? std::to_string(at < row_nodes.size() ? at : 0).c_str() : "", line.tail);
    return true;
}

// One round of the Grand Prix view model: its node, its selected_track and the track_list index of its track.
struct Round {
    uint8_t *node = nullptr, *selection = nullptr;
    size_t own = NO_ROW;
};

// Gives every round of the Grand Prix view model `vm` the list of `tab` (the shown tab when null: the last one on this
// view model, else opening_tab); false when the view model can't be read or its calendar takes no tabs.
bool fill_grand_prix(void *vm, const Tab *want)
{
    void *reg = registry();
    uint8_t *root = nullptr;
    uint8_t online = 0, custom = 0;
    auto at = reinterpret_cast<uintptr_t>(vm);
    if (!reg || !mem::read(at + VM_ROOT, root) || !root || !mem::read(at + GP_ONLINE, online) ||
        !mem::read(at + GP_CUSTOM, custom))
        return false;
    gp_fills++;
    if (online || !custom) {
        set_bool(reg, root, READY, false);
        if (auto line = gp_lines.note())
            swofty::log("[tracks] grand prix track tabs: %s calendar; its rounds keep every track and the tabs stay hidden%s",
                        online ? "an online" : "a set", line.tail);
        return false;
    }
    uint8_t *tracks = list_node(reg, root, TRACK_LIST), *tabs = list_node(reg, root, TABS);
    std::vector<uint8_t *> nodes;
    std::vector<uint32_t> names;
    if (!tracks || !tabs || !entries_of(tracks, nodes, names)) {
        set_bool(reg, root, READY, false);
        if (auto line = gp_lines.note())
            swofty::log("[tracks] grand prix track tabs: the view model's %s list could not be read; the rounds keep every "
                        "track%s",
                        tabs ? "track_list" : "track_tabs", line.tail);
        return false;
    }
    std::vector<uint8_t *> ends;
    for (uint8_t *n : nodes)
        ends.push_back(chain_end(n));
    std::vector<Round> rounds;
    std::vector<size_t> owns;
    for (size_t i = 0; i < MAX_ROUNDS; i++) {
        std::string path = "rounds[" + std::to_string(i) + "]";
        Round r;
        if (!(r.node = child(reg, root, path.c_str())))
            break;
        r.selection = child(reg, r.node, SELECTED_TRACK);
        uint8_t *end = r.selection ? chain_end(r.selection) : nullptr;
        for (size_t j = 0; end && j < ends.size(); j++)
            if (ends[j] == end) {
                r.own = j;
                break;
            }
        rounds.push_back(r);
        owns.push_back(r.own);
    }
    const trk::Base &base = trk::base();
    Tab tab = want ? *want : gp_vm.load() == vm ? Tab(gp_tab.load()) : opening_tab(base, names, owns);
    std::vector<size_t> picked = rows_of(base, names, tab);
    size_t bound = 0, repointed = 0;
    for (size_t i = 0; i < rounds.size(); i++) {
        uint8_t *list = list_node(reg, root, djb2(round_list_name(i)));
        if (!list)
            continue;
        reinterpret_cast<game::Vm_Node_Clear_t *>(calls.clear)(nullptr, list + 8);
        for (size_t j : round_rows(picked, rounds[i].own, names.size()))
            add_ref(reg, list, row_name(base, names[j]).c_str(), nodes[j]);
        if (!add_ref(reg, rounds[i].node, ROUND_TRACKS, list))
            continue;
        bound++;
        size_t own = rounds[i].own;
        if (own != NO_ROW && next_of(rounds[i].selection) != ends[own] && add_ref(reg, rounds[i].node, SELECTED_TRACK, ends[own]))
            repointed++;
    }
    show_tab(reg, root, tabs, tab, picked.empty());
    set_bool(reg, root, READY, true);
    gp_vm = vm;
    gp_tab = uint8_t(tab);
    if (auto line = gp_lines.note())
        swofty::log("[tracks] grand prix track tabs: %s tab, %zu of %zu track(s), %zu of %zu round(s) on it, %zu selection(s) "
                    "pointed back at their track%s",
                    tab_name(tab), picked.size(), names.size(), bound, rounds.size(), repointed, line.tail);
    return true;
}

}

bool resolve(std::string &missing)
{
    calls.set_ref = runtime::resolve_or_note("Vm_Set_NodeRef", missing);
    calls.list_child = runtime::resolve_or_note("Vm_GetOrCreate_ListChild", missing);
    calls.clear = runtime::resolve_or_note("Vm_Node_Clear", missing);
    calls.set_bool = runtime::resolve_or_note("Vm_Set_Bool", missing);
    calls.release = runtime::resolve_or_note("Vm_Release_Node", missing);
    calls.registry = runtime::resolve_or_note("g_Vm_Registry", missing);
    calls.empty = runtime::resolve_or_note("k_Vm_EmptyNodeHandle", missing);
    ready = missing.empty();
    return ready;
}

bool resolve_grand_prix(std::string &missing)
{
    calls.resolve = runtime::resolve_or_note("Vm_Resolve_RegistryNode", missing);
    gp_ready = resolve(missing) && calls.resolve;
    return gp_ready;
}

bool handled_grand_prix(void *vm, uint32_t hash)
{
    if (!gp_ready.load(std::memory_order_relaxed) || !vm)
        return false;
    Command c = command(hash);
    if (c != Command::base && c != Command::addon)
        return false;
    Tab t = c == Command::addon ? Tab::addon : Tab::base;
    if (gp_vm.load() != vm || Tab(gp_tab.load()) != t)
        fill_grand_prix(vm, &t);
    return true;
}

void refreshed_grand_prix(void *vm)
{
    if (gp_ready.load(std::memory_order_relaxed) && vm)
        fill_grand_prix(vm, nullptr);
}

uint64_t grand_prix_fills() { return gp_fills.load(); }

bool handled(void *vm, uint32_t hash)
{
    if (!ready.load(std::memory_order_relaxed) || !vm)
        return false;
    Command c = command(hash);
    switch (c) {
    case Command::other:
        return false;
    case Command::select:
        if (refuse_select(built_vm.load() == vm, shown_rows.load())) {
            if (auto line = refused_lines.note())
                swofty::log("[tracks] track tabs: select on the empty %s tab ignored%s", tab_name(Tab(shown_tab.load())),
                            line.tail);
            return true;
        }
        return false;
    case Command::refresh: {
        Tab t = initial(trk::base(), runtime::track_select_looked_up(), runtime::track_select_time_trial());
        fill(vm, t, c);
        return true;
    }
    case Command::base:
    case Command::addon: {
        Tab t = c == Command::addon ? Tab::addon : Tab::base;
        if (built_vm.load() == vm && Tab(shown_tab.load()) == t)
            return true;
        fill(vm, t, c);
        return true;
    }
    }
    return false;
}

}
