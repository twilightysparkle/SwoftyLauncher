#include "core/hooks/setup_layout_hooks.hpp"

#include "core/frontend/name_hash.hpp"
#include "core/frontend/vm_string.hpp"

#include "core/apply/content/setup_layout_parse.hpp"
#include "core/registry/table.hpp"
#include "core/hooks/context.hpp"
#include "core/hooks/hooks.hpp"
#include "core/hooks/setup_row_text.hpp"
#include "core/hooks/setup_wire_hooks.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <swofty/game.hpp>
#include <swofty/json.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <windows.h>

#include <safetyhook.hpp>

#include <algorithm>
#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iterator>
#include <map>
#include <memory>
#include <mutex>
#include <set>
#include <sstream>
#include <string>
#include <vector>

// The per-scope car setup screen (docs/reference/std/setup-layout.md), as far as the hooks go.
//
// Five game functions, found by byte scan on Steam 1.0.145 (build 26566308), where the KB addresses are not valid:
//   Game_CarSetupVm_PublishSetupCounts    (disk 0x140c14ce0): rcx vm, rdx the setup node (car at +0x28). It builds the
//                                         tabs in order, tab 7 only when the car's F1Tuning ballast range is open, then
//                                         publishes the tab count; the hook keeps the setup node for the build hook.
//   Game_CarSetupVm_BuildSetupGroupList   (disk 0x140c154f0): rcx vm, rdx u32 slider indexes, r8d count, r9 the
//                                         group list node, a fifth stack argument the tab slot 0 to 7. The group array
//                                         of a tab is replaced with the layout's rows for that tab (appended to the
//                                         game's in append mode), and right after tab 6 the core builds tab 7 itself
//                                         when the layout has it and the game will not.
//   Game_CarSetupVm_PopulateGarageMonitorSettings (disk 0x140c18640): one entry node per slider from the global
//                                         car_setup.sliders cells. A scope's layout is entered just before it runs.
//   the min, max and steps cells (rip-relative leas inside that function): three arrays of 42 handles, value at
//                                         [[cell + 8 * slider] + 8].
//   the number formatter's publish (UIVF, disk 0x15318f340 behind the jmp at 0x144296d50, KB 0x1539d21b0; in the
//                                         second code section, .data1 on the KB build and .trace on Steam): rcx the
//                                         element. When active (+0x5df bit 2) it resolves its output path (+0x48: 15
//                                         djb2 segments, count +0x78, absolute flag +0x79) in its scope's node
//                                         (Vm_Find_AncestorScopeComponent, the first call: +0xb0 the node holder unless
//                                         +0xf8 bit 0x20, a proxy holder followed to its target, the node at holder +8)
//                                         and writes the formatted text there. Each setup row's `value_format` element
//                                         writes `value_str` that way after every value change, so a row whose text
//                                         the layout controls is written again right after (setup_row_text.hpp).
// Each is looked up on its own. One that does not resolve logs a line and leaves the stock screen (a layout is then
// never entered), and the layout is left again, with its cells and strings put back, whenever the scope's facts stop
// matching (checked at every populate, at every Car_Setup_ApplyTuning and when the session start loads the fuel, so a
// session in another mode restores before its cars are tuned). The registry's layouts are read at the first of those and
// again whenever the setup screen opens. A row's name goes on the game's own text key for that slider (the lang override), a section's
// title on the tab's title key, the unit on the group's shared range key when every row of that group agrees. A row's
// description, and the name of a slider without a key of its own (2 and 3), go on the core's per-slider keys
// (row_desc_key, row_name_key), written into the row's entry and list row after every populate and value change. The layouts are the registry's setup.layout records, and SWOFTY_SETUP_LAYOUT_FILE (a
// JSON file with the `setup.layout` record, read in addition to the registry's, for development) and the probe from
// SWOFTY_SETUP_LAYOUT_LOG=1.

namespace {

namespace c = swofty_core::apply::content;
namespace hooks = swofty_core::hooks;

const runtime::Sig S_BUILD{"Game_CarSetupVm_BuildSetupGroupList",
                           "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC 08 02 00 00 C5 F8 29 B4 24 F0 01 00 00 44 89 C3 48",
                           0xc14a30,
                           runtime::Sig::addr,
                           0,
                           0,
                           0};
const runtime::Sig S_PUBLISH{"Game_CarSetupVm_PublishSetupCounts",
                             "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC A8 00 00 00 48 89 D3 48 89 CE 48 8B 41 68 48 8D 78 08 "
                             "48 85 C0 4C 8D 35",
                             0xc14220,
                             runtime::Sig::addr,
                             0,
                             0,
                             0};
const runtime::Sig S_POPULATE{"Game_CarSetupVm_PopulateGarageMonitorSettings",
                              "41 57 41 56 41 55 41 54 56 57 55 53 B8 58 77 00",
                              0xc17b80,
                              runtime::Sig::addr,
                              0,
                              0,
                              0};
const runtime::Sig S_CELLS{
    "site_Game_CarSetupVm_SliderCells",
    "48 8D 05 ?? ?? ?? ?? 48 8B 04 F0 48 8B 00 C5 F8 57 C0 C5 F0 57 C9 48 85 C0 74 05 C5 FA 10 48 08 48 8D 05 "
    "?? ?? ?? ?? 48 8B 04 F0 48 8B 00 48 85 C0 74 05 C5 FA 10 40 08 48 8D 05 ?? ?? ?? ?? 48 8B 04 F0",
    0xc198a0,
    runtime::Sig::addr,
    0,
    0,
    0};

const runtime::Sig S_VALUE_CHANGED{"Car_Setup_OnValueChanged",
                                   "41 57 41 56 56 57 55 53 48 81 EC 08 01 00 00 C5 F8 29 B4 24 F0 00 00 00 83 7A 08 02 0F 84 ?? "
                                   "?? ?? ?? 48 89 CE 48 8B 42 10 4C 8B 00 B9 E0 08 00 00 BA 02 00 00 00 B8 20 06 00 00 41",
                                   0xc1e690,
                                   runtime::Sig::addr,
                                   0,
                                   0,
                                   0};

const runtime::Sig S_FORMAT{"Ui_ValueFormatter_Publish",
                            "41 57 41 56 41 54 56 57 53 48 83 EC 28 F6 81 DF 05 00 00 02 0F 84 ?? ?? ?? ?? 48 89 CE 80 B9 C0 00 "
                            "00 00 00 0F 84",
                            0x139d21b0,
                            runtime::Sig::addr,
                            0,
                            0,
                            0,
                            ".data1"};

const runtime::Sig S_RESOLVE{"Vm_Path_Resolve_Node",
                             "41 57 41 56 41 54 56 57 53 48 83 EC 28 4C 89 C3 48 89 D7 44 0F B6 72 78",
                             0x42906a0,
                             runtime::Sig::addr,
                             0,
                             0,
                             0};

safetyhook::InlineHook h_build, h_populate, h_changed, h_publish, h_format;
thread_local void *t_setup;
std::mutex g_lock;
bool g_armed, g_probe, g_cells_ok;
uintptr_t g_max, g_min, g_steps;

namespace rt = swofty_core::hooks::setup_row_text;
std::mutex g_text_lock;
std::vector<rt::Row> g_texts;
std::atomic<bool> g_texts_live{false};
std::vector<rt::GroupRow> g_group;
using ScopeFn = void *(*)(void *);
ScopeFn g_scope;
using ResolveFn = void **(*)(void *registry, const void *path, void **start);
ResolveFn g_resolve;

using Entry = c::ParsedLayout;
std::vector<Entry> g_layouts;
int g_active = -1;
bool g_loaded, g_screen_opened;
std::atomic<bool> g_room_reads{false};
c::ScopeSwitch g_switch;
std::vector<std::string> g_keys;
std::set<int> g_row_descs, g_row_names;
std::set<std::string> g_said;

void say_once(const std::string &line)
{
    if (g_said.insert(line).second)
        swofty::log("%s", line.c_str());
}

bool cell(uintptr_t base, int slider, uintptr_t &value)
{
    uintptr_t handle = 0, node = 0, at = base + uintptr_t(slider) * 8;
    if (!swofty::mem::read(at, handle) || !handle || !swofty::mem::read(handle, node) || !node)
        return false;
    value = node + 8;
    return swofty::mem::readable(value, 4);
}

bool read_cells(int slider, float &mn, float &mx, int &steps)
{
    uintptr_t a = 0, b = 0, d = 0;
    if (!cell(g_min, slider, a) || !cell(g_max, slider, b) || !cell(g_steps, slider, d))
        return false;
    return swofty::mem::read(a, mn) && swofty::mem::read(b, mx) && swofty::mem::read(d, steps);
}

void write_cells(int slider, float mn, float mx, int steps)
{
    uintptr_t a = 0, b = 0, d = 0;
    if (!cell(g_min, slider, a) || !cell(g_max, slider, b) || !cell(g_steps, slider, d))
        return;
    std::memcpy(reinterpret_cast<void *>(a), &mn, sizeof mn);
    std::memcpy(reinterpret_cast<void *>(b), &mx, sizeof mx);
    std::memcpy(reinterpret_cast<void *>(d), &steps, sizeof steps);
}

bool add_layout(const std::string &id, const swofty::json::Value &rec, const char *from)
{
    Entry e;
    std::string why;
    if (!c::parse_setup_layout(id, rec, e, &why)) {
        say_once("[setups] layout " + id + " (" + from + ") refused: " + why);
        return false;
    }
    g_layouts.push_back(std::move(e));
    return true;
}

void load_layouts()
{
    g_loaded = true;
    g_layouts.clear();
    auto &store = swofty_core::registry::store();
    for (const std::string &id : store.list("setup.layout", "")) {
        auto rec = store.get("setup.layout", id);
        if (rec.status == swofty_core::registry::Status::ok)
            add_layout(id, rec.value, "registry");
    }
    size_t from_registry = g_layouts.size();
    const char *path = std::getenv("SWOFTY_SETUP_LAYOUT_FILE");
    if (path && *path) {
        std::ifstream f(path, std::ios::binary);
        std::stringstream ss;
        ss << f.rdbuf();
        swofty::json::Error err;
        auto doc = ss.str().empty() ? swofty::json::Value() : swofty::json::parse(ss.str(), &err);
        const auto &all = doc.is_object() ? doc["setup.layout"] : doc;
        if (!all.is_object())
            swofty::log("[setups] layout file %s cannot be read or has no setup.layout record", path);
        else
            for (const auto &kv : *all.if_object())
                add_layout("file/" + kv.first, kv.second, "SWOFTY_SETUP_LAYOUT_FILE");
    }
    say_once("[setups] " + std::to_string(g_layouts.size()) + " setup layout(s): " + std::to_string(from_registry) +
             " from the registry, " + std::to_string(g_layouts.size() - from_registry) + " from SWOFTY_SETUP_LAYOUT_FILE");
}

bool steps_now(c::SetupSteps &steps)
{
    for (int i = 0; i < c::SETUP_SLIDER_COUNT; i++) {
        float mn = 0, mx = 0;
        if (!read_cells(i, mn, mx, steps[size_t(i)]))
            return false;
    }
    return true;
}

bool early_off()
{
    static const bool off = [] {
        char v[8] = {};
        return GetEnvironmentVariableA("SWOFTY_SETUP_LAYOUT_EARLY", v, sizeof v) && v[0] == '0';
    }();
    return off;
}

int wanted()
{
    if (!c::layout_may_be_on(g_screen_opened, swofty_core::setup_wire_hooks::armed(), early_off()))
        return -1;
    if (!g_loaded)
        load_layouts();
    auto facts = hooks::core().current();
    return c::pick_layout(g_layouts, facts.get());
}

void put_strings(const c::Layout &l)
{
    auto *lang = runtime::lang_table();
    if (!lang || !lang->available || !lang->available()) {
        say_once("[setups] layout: the text override is not available; names and units stay the game's");
        return;
    }
    for (const auto &t : c::title_overrides(l))
        if (lang->override_set("*", t.key.c_str(), t.text.c_str()) == 0)
            g_keys.push_back(t.key);
    std::map<std::string, std::set<std::string>> units;
    for (const auto &s : l.sections)
        for (const auto &r : s.rows) {
            const char *k = c::name_key(r.slider);
            if (*k && !r.name.empty() && lang->override_set("*", k, r.name.c_str()) == 0)
                g_keys.push_back(k);
            else if (!*k && !r.name.empty() && lang->override_set("*", c::row_name_key(r.slider).c_str(), r.name.c_str()) == 0) {
                g_keys.push_back(c::row_name_key(r.slider));
                g_row_names.insert(r.slider);
            }
            if (!r.desc.empty() && lang->override_set("*", c::row_desc_key(r.slider).c_str(), r.desc.c_str()) == 0) {
                g_keys.push_back(c::row_desc_key(r.slider));
                g_row_descs.insert(r.slider);
            }
            const char *u = c::unit_key(r.slider);
            if (*u && !r.unit.empty())
                units[u].insert(r.unit);
        }
    for (const auto &[key, set] : units) {
        if (set.size() != 1) {
            say_once("[setups] layout: the rows sharing " + key + " give different units; the game's unit stays");
            continue;
        }
        if (lang->override_set("*", key.c_str(), set.begin()->c_str()) == 0)
            g_keys.push_back(key);
    }
}

void drop_strings()
{
    auto *lang = runtime::lang_table();
    if (lang && lang->override_clear)
        for (const auto &k : g_keys)
            lang->override_clear("*", k.c_str());
    g_keys.clear();
    g_row_descs.clear();
    g_row_names.clear();
}

void probe_cells(const char *when)
{
    if (!g_probe)
        return;
    for (int i = 0; i < c::SETUP_SLIDER_COUNT; i++) {
        float mn = 0, mx = 0;
        int st = 0;
        if (!read_cells(i, mn, mx, st)) {
            swofty::log("[setup-layout] %s slider %d: cells unreadable", when, i);
            continue;
        }
        swofty::log("[setup-layout] %s slider %d key %s min %g max %g steps %d", when, i, c::name_key(i), mn, mx, st);
    }
}

void forget_row_texts()
{
    std::lock_guard<std::mutex> g(g_text_lock);
    g_texts.clear();
    g_group.clear();
    g_texts_live.store(false, std::memory_order_release);
}

void refresh_locked()
{
    if (!g_armed || !g_cells_ok)
        return;
    int want = wanted();
    if (want == g_active)
        return;
    if (g_active >= 0) {
        g_switch.leave(write_cells);
        drop_strings();
        forget_row_texts();
        swofty::log("[setups] layout %s left: the setup cells and texts are the game's again",
                    g_layouts[g_active].layout.id.c_str());
    }
    g_active = want;
    if (want < 0)
        return;
    const auto &l = g_layouts[want].layout;
    g_switch.enter(l, read_cells, write_cells);
    put_strings(l);
    swofty::log("[setups] layout %s entered: %zu cell swap(s), %zu text(s)", l.id.c_str(), g_switch.saved(), g_keys.size());
}

void reload_locked()
{
    if (g_active >= 0) {
        g_switch.leave(write_cells);
        drop_strings();
        forget_row_texts();
        g_active = -1;
    }
    load_layouts();
}

constexpr uintptr_t VM_ENTRY_FIRST = 0x360, VM_ENTRY_GROUP = 0x840, VM_ENTRY_STRIDE = 0x2c0, VM_SETUP = 0x268;
constexpr uintptr_t SETUP_STEPS = 0x70, SETUP_SLOT_SIZE = 0x550;

constexpr uintptr_t HOLDER_NODE = 8;

uintptr_t entry_slot(void *vm, int slider)
{
    return uintptr_t(vm) + VM_ENTRY_FIRST + uintptr_t(slider / 3) * VM_ENTRY_GROUP + uintptr_t(slider % 3) * VM_ENTRY_STRIDE;
}

bool slot_parent(uintptr_t slot, void *&parent)
{
    uintptr_t holder = 0;
    if (!swofty::mem::read(slot, holder) || !holder)
        return false;
    parent = reinterpret_cast<void *>(holder + HOLDER_NODE);
    return true;
}

bool stored_step(void *vm, int slider, int &step)
{
    uintptr_t setup = 0;
    uint8_t slot = 0;
    if (!swofty::mem::read(uintptr_t(vm) + VM_SETUP, setup) || !setup || !swofty::mem::read(setup + 1, slot))
        return false;
    return swofty::mem::read(setup + SETUP_STEPS + uintptr_t(slider) * 4 + uintptr_t(slot) * SETUP_SLOT_SIZE, step);
}

uintptr_t resolve(void *reg, const rt::VmPath &path, void **start)
{
    static const rt::VmPath none = rt::leaf_path(frontend::name_hash::djb2("swofty_no_such_leaf"));
    if (!g_resolve || !reg || !start || !*start)
        return 0;
    void **miss = g_resolve(reg, &none, start), **found = g_resolve(reg, &path, start);
    return found && found != miss ? uintptr_t(*found) : 0;
}

constexpr uintptr_t FMT_OUTPUT = 0x48, PATH_COUNT = 0x78, PATH_ABSOLUTE = 0x79, SCOPE_HOLDER = 0xb0, SCOPE_FLAGS = 0xf8,
                    HOLDER_NEXT = 0x58;
constexpr uint8_t SCOPE_DETACHED = 0x20;
constexpr uintptr_t LIST_ROOT = 8;
constexpr int PROXY_DEPTH = 0x62;
constexpr size_t VT_IS_PROXY = 6, VT_TARGET = 7;
constexpr uint32_t VALUE_STR = frontend::name_hash::djb2("value_str");

template <class R> R virtual_call(uintptr_t obj, size_t slot)
{
    auto vt = *reinterpret_cast<void ***>(obj);
    return reinterpret_cast<R (*)(void *)>(vt[slot])(reinterpret_cast<void *>(obj));
}

uintptr_t final_handle(uintptr_t holder)
{
    for (int depth = 0; holder && virtual_call<bool>(holder, VT_IS_PROXY); depth++) {
        uintptr_t next = 0;
        if (depth >= PROXY_DEPTH || !swofty::mem::read(holder + HOLDER_NEXT, next) || !next)
            return 0;
        auto *target = virtual_call<uintptr_t *>(next, VT_TARGET);
        if (!target || !*target)
            return 0;
        holder = *target;
    }
    return holder ? holder + HOLDER_NODE : 0;
}

uintptr_t scope_handle(void *element)
{
    uintptr_t scope = uintptr_t(g_scope(element)), holder = 0;
    uint8_t flags = 0;
    if (!scope || !swofty::mem::read(scope + SCOPE_FLAGS, flags) || (flags & SCOPE_DETACHED) ||
        !swofty::mem::read(scope + SCOPE_HOLDER, holder) || !holder)
        return 0;
    return final_handle(holder);
}

uintptr_t node_at(uintptr_t handle)
{
    uintptr_t node = 0;
    return handle && swofty::mem::read(handle, node) ? node : 0;
}

uintptr_t group_row_handle(void *reg, uintptr_t list, uint32_t tab, int slider, uintptr_t *link = nullptr)
{
    static const uint32_t GROUP = frontend::name_hash::djb2("group");
    uintptr_t root = 0;
    if (!reg || !list || tab >= uint32_t(c::LAYOUT_TABS) || slider < 0 || size_t(slider) >= std::size(rt::GROUP_ROW_NAMES) ||
        !swofty::mem::read(list + LIST_ROOT, root) || !root)
        return 0;
    rt::VmPath path = rt::group_row_path(frontend::name_hash::djb2(c::TAB_NAMES[tab]), GROUP,
                                         frontend::name_hash::djb2(rt::GROUP_ROW_NAMES[slider]));
    uintptr_t child = resolve(reg, path, reinterpret_cast<void **>(root + HOLDER_NODE));
    if (link)
        *link = child;
    return child ? final_handle(child) : 0;
}

void record_group(void *list, const uint32_t *idx, uint32_t n, uint32_t tab)
{
    void *reg = *swofty::game::g_Vm_Registry;
    if (!reg || !list || !idx)
        return;
    std::vector<rt::GroupRow> rows;
    std::string seen;
    for (uint32_t i = 0; i < n; i++) {
        uintptr_t link = 0, node = node_at(group_row_handle(reg, uintptr_t(list), tab, int(idx[i]), &link));
        if (node)
            rows.push_back({node, int(idx[i]), tab, uintptr_t(list)});
        if (g_probe) {
            char one[80];
            std::snprintf(one, sizeof one, "%s%u:%p>%p", i ? " " : "", idx[i], reinterpret_cast<void *>(link),
                          reinterpret_cast<void *>(node));
            seen += one;
        }
    }
    if (g_probe)
        swofty::log("[setup-layout] tab %u list rows under %p: %s", tab, list, seen.c_str());
    std::lock_guard<std::mutex> g(g_text_lock);
    rt::add_group_rows(g_group, rows);
}

void put_row_key(void *reg, void *entry, const std::vector<rt::GroupRow> &group, int slider, const char *field,
                 const std::string &key)
{
    frontend::vm::set_string(reg, entry, field, key.c_str());
    if (const rt::GroupRow *g = rt::group_row_of(group, slider))
        if (uintptr_t row = group_row_handle(reg, g->list, g->tab, slider))
            frontend::vm::set_string(reg, reinterpret_cast<void *>(row), field, key.c_str());
    if (g_probe)
        swofty::log("[setup-layout] slider %d %s key %s (entry %p)", slider, field, key.c_str(), entry);
}

void put_row_texts(void *vm)
{
    void *reg = *swofty::game::g_Vm_Registry;
    if (g_active < 0 || !vm || !reg)
        return;
    std::vector<rt::Row> rows;
    std::vector<rt::GroupRow> group;
    {
        std::lock_guard<std::mutex> g(g_text_lock);
        group = g_group;
    }
    for (const auto &sec : g_layouts[g_active].layout.sections)
        for (const auto &r : sec.rows) {
            uintptr_t slot = entry_slot(vm, r.slider);
            void *parent = nullptr;
            if (!slot_parent(slot, parent))
                continue;
            if (g_row_descs.count(r.slider))
                put_row_key(reg, parent, group, r.slider, "desc", c::row_desc_key(r.slider));
            if (g_row_names.count(r.slider))
                put_row_key(reg, parent, group, r.slider, "name", c::row_name_key(r.slider));
            if (!c::controls_text(r))
                continue;
            float mn = 0, mx = 0;
            int game_steps = 0, step = 0;
            if (!read_cells(r.slider, mn, mx, game_steps) || !stored_step(vm, r.slider, step))
                continue;
            int steps = game_steps > 0 ? game_steps : 1;
            uint8_t no = 0;
            std::string value = c::value_text(r, step, steps), range = c::range_text_of(r, steps);
            if (!value.empty()) {
                frontend::vm::set_string(reg, parent, "value_str", value.c_str());
                if (const rt::GroupRow *g = rt::group_row_of(group, r.slider))
                    if (uintptr_t row = group_row_handle(reg, g->list, g->tab, r.slider))
                        frontend::vm::set_string(reg, reinterpret_cast<void *>(row), "value_str", value.c_str());
                rows.push_back({value, r.slider});
            }
            swofty::game::Vm_Set_Bool(reg, parent, "range_localise", &no, 1);
            frontend::vm::set_string(reg, parent, "range_desc", range.c_str());
            if (g_probe)
                swofty::log("[setup-layout] slider %d step %d/%d text '%s' range '%s' (entry %p)", r.slider, step, steps,
                            value.c_str(), range.c_str(), parent);
        }
    std::lock_guard<std::mutex> g(g_text_lock);
    g_texts = std::move(rows);
    g_texts_live.store(!g_texts.empty(), std::memory_order_release);
}

std::atomic<int> g_format_told{0}, g_format_leaf_told{0};

std::mutex g_seen_lock;
std::vector<std::pair<uintptr_t, uintptr_t>> g_seen;

void probe_format(void *element, bool live, bool read, bool leaf, uint64_t first, uint8_t count, uint8_t absolute, uintptr_t node,
                  int slider)
{
    if (!(leaf && live)) {
        if (g_format_told.fetch_add(1) < 6)
            swofty::log("[setup-layout] formatter %p, rows %s: output %s count %u absolute %u first %016llx (value_str %08x)",
                        element, live ? "live" : "none", read ? "read" : "unreadable", count, absolute, (unsigned long long)first,
                        VALUE_STR);
        return;
    }
    {
        std::lock_guard<std::mutex> g(g_seen_lock);
        auto key = std::make_pair(uintptr_t(element), node);
        if (g_seen.size() >= 256 || std::find(g_seen.begin(), g_seen.end(), key) != g_seen.end())
            return;
        g_seen.push_back(key);
    }
    swofty::log("[setup-layout] formatter %p: list row %p, %s %d", element, reinterpret_cast<void *>(node),
                slider >= 0 ? "slider" : "no row", slider);
}

uintptr_t d_format(void *element)
{
    auto ret = h_format.call<uintptr_t>(element);
    bool live = g_texts_live.load(std::memory_order_acquire);
    if (!live && !g_probe)
        return ret;
    uintptr_t e = uintptr_t(element);
    uint64_t first = 0;
    uint8_t count = 0, absolute = 0;
    bool read = swofty::mem::read(e + FMT_OUTPUT, first) && swofty::mem::read(e + FMT_OUTPUT + PATH_COUNT, count) &&
                swofty::mem::read(e + FMT_OUTPUT + PATH_ABSOLUTE, absolute);
    bool leaf = read && rt::writes_leaf(first, count, absolute, VALUE_STR);
    if (!live || !leaf) {
        if (g_probe)
            probe_format(element, live, read, leaf, first, count, absolute, 0, -1);
        return ret;
    }
    void *reg = *swofty::game::g_Vm_Registry;
    uintptr_t handle = scope_handle(element), node = node_at(handle);
    std::string text;
    int slider = -1;
    {
        std::lock_guard<std::mutex> g(g_text_lock);
        if (const rt::Row *r = rt::row_of_slider(g_texts, rt::slider_of(g_group, node))) {
            text = r->text;
            slider = r->slider;
        }
    }
    if (g_probe)
        probe_format(element, live, read, leaf, first, count, absolute, node, slider);
    if (slider < 0 || !reg)
        return ret;
    frontend::vm::set_string(reg, reinterpret_cast<void *>(handle), "value_str", text.c_str());
    if (g_probe && g_format_leaf_told.fetch_add(1) < 200)
        swofty::log("[setup-layout] slider %d: the formatter wrote value_str, text '%s' written back", slider, text.c_str());
    return ret;
}

ScopeFn scope_call(uintptr_t publish)
{
    constexpr uint32_t MOV_RCX_RSI_CALL = 0xe8f18948;
    for (uintptr_t at = publish; at < publish + 0x60; at++) {
        uint32_t bytes = 0;
        int32_t rel = 0;
        if (swofty::mem::read(at, bytes) && bytes == MOV_RCX_RSI_CALL && swofty::mem::read(at + 4, rel))
            return reinterpret_cast<ScopeFn>(at + 8 + intptr_t(rel));
    }
    return nullptr;
}

void d_changed(void *vm, void *change)
{
    h_changed.call<void>(vm, change);
    std::lock_guard<std::mutex> g(g_lock);
    put_row_texts(vm);
}

constexpr uintptr_t SETUP_CAR = 0x28, CAR_TUNING = 0x590, TUNING_COMZ_MIN = 0x28, TUNING_COMZ_MAX = 0x2c,
                    TUNING_BRAKE_COOLING_FRONT_MIN = 0x108;
constexpr uint32_t BALLAST_TAB = 7, LAST_FIXED_TAB = 6;

bool tuning_of(void *setup, uintptr_t &tuning)
{
    uintptr_t car = 0;
    return setup && swofty::mem::read(uintptr_t(setup) + SETUP_CAR, car) && car && swofty::mem::read(car + CAR_TUNING, tuning) &&
           tuning;
}

bool game_builds_ballast(void *setup, bool &builds)
{
    uintptr_t tuning = 0;
    float mn = 0, mx = 0;
    if (!tuning_of(setup, tuning) || !swofty::mem::read(tuning + TUNING_COMZ_MIN, mn) ||
        !swofty::mem::read(tuning + TUNING_COMZ_MAX, mx))
        return false;
    builds = !(mn == mx);
    return true;
}

std::string joined(const uint32_t *v, uint32_t n)
{
    std::string out;
    for (uint32_t i = 0; i < n && v; i++)
        out += (i ? "," : "") + std::to_string(v[i]);
    return out;
}

uint64_t build_rows(void *vm, const std::vector<uint32_t> &rows, void *node, uint32_t tab, const uint32_t *game, uint32_t count)
{
    thread_local uint32_t buf[c::SETUP_SLIDER_COUNT];
    uint32_t n = uint32_t(std::min(rows.size(), size_t(c::SETUP_SLIDER_COUNT)));
    for (uint32_t i = 0; i < n; i++)
        buf[i] = rows[i];
    if (g_probe)
        swofty::log("[setup-layout] tab %u (%s) scope %s: game [%s] -> layout [%s]", tab, c::TAB_NAMES[tab],
                    g_layouts[g_active].layout.id.c_str(), joined(game, count).c_str(), joined(buf, n).c_str());
    uint64_t r = h_build.call<uint64_t>(vm, buf, n, node, tab);
    record_group(node, buf, n, tab);
    return r;
}

uint64_t d_build(void *vm, uint32_t *idx, uint32_t count, void *node, uint32_t tab)
{
    std::lock_guard<std::mutex> g(g_lock);
    if (g_active < 0 || tab >= uint32_t(c::LAYOUT_TABS)) {
        if (g_probe)
            swofty::log("[setup-layout] tab %u scope none: game [%s]", tab, joined(idx, count).c_str());
        return h_build.call<uint64_t>(vm, idx, count, node, tab);
    }
    const auto &l = g_layouts[g_active].layout;
    uint64_t r = build_rows(vm, c::tab_rows(l, int(tab), idx, count), node, tab, idx, count);
    bool builds = true;
    if (tab == LAST_FIXED_TAB && c::has_tab(l, int(BALLAST_TAB))) {
        if (!game_builds_ballast(t_setup, builds))
            say_once("[setups] layout " + l.id + ": the car's tuning cannot be read; tab 7 shows only where the game builds it");
        else if (!builds)
            build_rows(vm, c::tab_rows(l, int(BALLAST_TAB), nullptr, 0), node, BALLAST_TAB, nullptr, 0);
    }
    return r;
}

void d_publish(void *vm, void *setup)
{
    t_setup = setup;
    {
        std::lock_guard<std::mutex> g(g_text_lock);
        g_group.clear();
    }
    if (g_probe) {
        uintptr_t tuning = 0;
        float v[10] = {};
        if (tuning_of(setup, tuning) && swofty::mem::read(tuning + TUNING_COMZ_MIN, v[0]) &&
            swofty::mem::read(tuning + TUNING_COMZ_MAX, v[1]))
            for (int i = 0; i < 8; i++)
                swofty::mem::read(tuning + TUNING_BRAKE_COOLING_FRONT_MIN + uintptr_t(i) * 4, v[2 + i]);
        swofty::log("[setup-layout] publish: tuning %p ballast %g..%g brake cooling %g..%g %g..%g duct %g..%g %g..%g",
                    reinterpret_cast<void *>(tuning), v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8], v[9]);
    }
    h_publish.call<void>(vm, setup);
    t_setup = nullptr;
}

uint64_t d_populate(void *vm)
{
    {
        std::lock_guard<std::mutex> g(g_lock);
        g_screen_opened = true;
        reload_locked();
        refresh_locked();
        if (g_probe) {
            auto facts = hooks::core().current();
            swofty::log("[setup-layout] setup screen opens: scope %s, %zu layout(s) known, facts %s",
                        g_active >= 0 ? g_layouts[g_active].layout.id.c_str() : "none", g_layouts.size(),
                        facts ? hooks::summary(*facts).c_str() : "none");
            probe_cells("populate");
        }
    }
    uint64_t r = h_populate.call<uint64_t>(vm);
    std::lock_guard<std::mutex> g(g_lock);
    put_row_texts(vm);
    return r;
}

}

namespace swofty_core::setup_layout_hooks {

void refresh()
{
    if (!g_armed)
        return;
    std::lock_guard<std::mutex> g(g_lock);
    refresh_locked();
}

bool slider_cells(int slider, float &min, float &max, int &steps)
{
    if (!g_cells_ok || slider < 0 || slider >= c::SETUP_SLIDER_COUNT)
        return false;
    return read_cells(slider, min, max, steps);
}

bool wire_read_tables(std::vector<c::WireTable> &tables)
{
    if (!g_cells_ok)
        return false;
    std::lock_guard<std::mutex> g(g_lock);
    if (!g_loaded)
        load_layouts();
    c::WireTable own{"this game", {}};
    if (!steps_now(own.steps))
        return false;
    c::WireTable stock{"the game without a setup layout", own.steps};
    g_switch.without(stock.steps);
    tables.clear();
    c::add_wire_table(tables, std::move(own));
    c::add_wire_table(tables, stock);
    for (const auto &e : g_layouts)
        c::add_wire_table(tables, {"layout " + e.layout.id, c::steps_with(e.layout, stock.steps)});
    return true;
}

bool wire_write_steps(c::SetupSteps &steps)
{
    if (!g_cells_ok)
        return false;
    std::lock_guard<std::mutex> g(g_lock);
    if (!steps_now(steps))
        return false;
    steps = g_switch.message_steps(steps, g_screen_opened, g_room_reads.load());
    return true;
}

uint32_t layouts_print()
{
    if (!g_cells_ok)
        return 0;
    std::lock_guard<std::mutex> g(g_lock);
    if (!g_loaded)
        load_layouts();
    c::SetupSteps stock;
    if (!steps_now(stock))
        return 0;
    g_switch.without(stock);
    std::vector<c::WireTable> all;
    for (const auto &e : g_layouts)
        all.push_back({e.layout.id, c::steps_with(e.layout, stock)});
    return c::wire_tables_print(stock, std::move(all));
}

void room_reads_layout(bool every_game)
{
    static const bool off = [] {
        char v[8] = {};
        return GetEnvironmentVariableA("SWOFTY_SETUP_ROOM_WIDTHS", v, sizeof v) && v[0] == '0';
    }();
    bool on = every_game && !off;
    if (g_room_reads.exchange(on) != on)
        swofty::log("[setups] room: car setups go out %s before the setup screen opened",
                    on ? "in the layout's steps also" : "without the layout's steps");
}

void arm()
{
    char probe[8] = {};
    g_probe = GetEnvironmentVariableA("SWOFTY_SETUP_LAYOUT_LOG", probe, sizeof probe) && probe[0] && probe[0] != '0';
    uintptr_t cells = runtime::find(S_CELLS, "setups", "setups");
    uintptr_t build = runtime::find(S_BUILD, "setups", "setups");
    uintptr_t populate = runtime::find(S_POPULATE, "setups", "setups");
    uintptr_t changed = runtime::find(S_VALUE_CHANGED, "setups", "setups");
    if (!build || !populate || !cells) {
        swofty::log("[setups] layout: %s did not resolve on this build; the setup screen stays the game's", !build ? S_BUILD.what
                                                                                                            : !populate
                                                                                                                ? S_POPULATE.what
                                                                                                                : S_CELLS.what);
        return;
    }
    auto rel = [&](size_t off) {
        int32_t d = 0;
        if (!swofty::mem::read(cells + off + 3, d))
            return uintptr_t(0);
        return cells + off + 7 + d;
    };
    g_max = rel(0);
    g_min = rel(0x20);
    g_steps = rel(0x38);
    if (!g_max || !g_min || !g_steps || g_min != g_max + 0x150 || g_steps != g_min + 0x150) {
        swofty::log("[setups] layout: the slider cells are not three arrays 0x150 apart (max %p min %p steps %p); the setup "
                    "screen stays the game's",
                    reinterpret_cast<void *>(g_max), reinterpret_cast<void *>(g_min), reinterpret_cast<void *>(g_steps));
        return;
    }
    g_cells_ok = true;
    auto b = runtime::loader::install(h_build, build, S_BUILD.what, reinterpret_cast<void *>(&d_build));
    auto p = runtime::loader::install(h_populate, populate, S_POPULATE.what, reinterpret_cast<void *>(&d_populate));
    if (!b || !p) {
        swofty::log("[setups] layout: a hook failed (%s); the setup screen stays the game's", (!b ? b.error : p.error).c_str());
        h_build = {};
        h_populate = {};
        return;
    }
    if (uintptr_t publish = runtime::find(S_PUBLISH, "setups", "setups")) {
        auto pu = runtime::loader::install(h_publish, publish, S_PUBLISH.what, reinterpret_cast<void *>(&d_publish));
        if (!pu) {
            swofty::log("[setups] layout: the publish hook failed (%s); a layout's tab 7 shows only where the game builds it",
                        pu.error.c_str());
            h_publish = {};
        }
    } else
        swofty::log("[setups] layout: %s did not resolve; a layout's tab 7 shows only where the game builds it", S_PUBLISH.what);
    if (changed) {
        auto ch = runtime::loader::install(h_changed, changed, S_VALUE_CHANGED.what, reinterpret_cast<void *>(&d_changed));
        if (!ch) {
            swofty::log("[setups] layout: the value-change hook failed (%s); row texts refresh only when the screen opens",
                        ch.error.c_str());
            h_changed = {};
        }
    } else
        swofty::log("[setups] layout: %s did not resolve; row texts refresh only when the screen opens", S_VALUE_CHANGED.what);
    uintptr_t format = runtime::find(S_FORMAT, "setups", "setups");
    g_resolve = reinterpret_cast<ResolveFn>(runtime::find(S_RESOLVE, "setups", "setups"));
    if (!g_resolve)
        swofty::log("[setups] layout: %s did not resolve; a row's label or format is written back only where the "
                    "formatter's scope is the entry itself",
                    S_RESOLVE.what);
    g_scope = format ? scope_call(format) : nullptr;
    if (g_scope) {
        auto f = runtime::loader::install(h_format, format, S_FORMAT.what, reinterpret_cast<void *>(&d_format));
        if (!f) {
            swofty::log("[setups] layout: the formatter hook failed (%s); a row's label or format shows only until the "
                        "game formats it",
                        f.error.c_str());
            h_format = {};
        }
    } else
        swofty::log("[setups] layout: %s did not resolve; a row's label or format shows only until the game formats it",
                    S_FORMAT.what);
    g_armed = true;
    swofty::log("[setups] layout hooks armed: probe %s", g_probe ? "on" : "off");
}

}
