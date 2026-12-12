#include "core/frontend/mfd_rows.hpp"

#include "core/frontend/classic_front_wing.hpp"
#include "core/frontend/mfd_rows_logic.hpp"
#include "core/frontend/node_calls.hpp"
#include "core/frontend/node_ref_logic.hpp"
#include "core/frontend/ui_vm.hpp"
#include "core/hooks/core_events.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/json.hpp"
#include "core/runtime/resolve.hpp"
#include "core/runtime/runtime.hpp"
#include "core/runtime/settings.hpp"

#include <safetyhook.hpp>
#include <swofty/game.hpp>
#include <swofty/mem.hpp>
#include <swofty/mfd.hpp>
#include <swofty/mixin.hpp>

#include <algorithm>
#include <atomic>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <optional>
#include <string>
#include <vector>

// The addon rows of the race MFD. The launcher's UI build clones the pit page's repair row for each one, binds it to
// ui_menu_data.swofty.mfd_r<slot> and makes its navLeft and navRight raise the commands swofty_mfd_<slot>_left and
// _right. A raised command reaches Vm_Dispatch_BindingMessage as message 0x4c whether or not a view model is bound to
// the row, so a wrap there steps the row. The rows' text, tone, visible and enabled leaves are written, and hud.mfd.row
// fired, from the flow thread's tick.

namespace frontend::mfd_rows {

namespace {

const runtime::Sig S_DISPATCH{"Vm_Dispatch_BindingMessage", "41 57 41 56 41 55 41 54 56 57 55 53 48 83 EC 28 8B 42 14 48 85 C0",
                              0x42c00e0};

const runtime::Sig S_CHILD{"Vm_GetOrCreate_ChildNode",
                           "41 56 56 57 55 53 48 83 EC 30 48 89 CB 48 8B 0A 48 85 C9 74 59 4C 89 C6 48 89 D7 41 8B 28 48 8B "
                           "01 FF 50 28 84 C0 74 0D",
                           0x42b2bf0};

using Child_t = void **(void *registry, void *parent, const uint32_t *hash);

constexpr uint32_t MSG_COMMAND = 0x4c;
constexpr size_t MSG_TYPE = 0x10, MSG_NAME = 0x20;

struct Fired {
    size_t slot;
    Step step;
    bool right;
};

struct Host {
    std::mutex lock;
    std::vector<Row> rows;
    std::vector<AddonSpec> addons;
    PitInfo pit;
    bool pit_on = false;
    bool classic_wing = false;
    std::vector<Fired> fired;
    std::vector<uint32_t> seen;
    Commands commands{0};
    safetyhook::InlineHook hook;
    bool trace = false;
    std::atomic<int> traced{0};
    std::atomic<bool> pending{false};
    uintptr_t epoch = 0;
    uint64_t next_check = 0;
    int failed_told = 0;
    uintptr_t child = 0, list_child = 0;
    void *lists[3] = {};
    bool list_told[3] = {};
    frontend::node_calls::Calls calls;
};

Host &host()
{
    static Host h;
    return h;
}

std::vector<AddonSpec> parse(const std::string &text)
{
    std::vector<AddonSpec> out;
    json::Value doc;
    if (text.empty() || !json::parse(text, doc))
        return out;
    for (auto &ja : doc.field("addons", "mods").a) {
        AddonSpec a;
        a.id = ja["id"].str();
        a.enabled = ja["enabled"].type == json::Value::Bool ? ja["enabled"].b : true;
        a.has_page = ja["mfd_page"].type == json::Value::Obj;
        for (auto &jr : ja["mfd_rows"].a) {
            RowSpec r;
            r.id = jr["id"].str();
            r.page = jr["page"].str();
            for (auto &v : jr["values"].a)
                r.values.push_back(v.str());
            r.value = uint32_t(jr["default"].num(0));
            r.read_only = jr["read_only"].type == json::Value::Bool && jr["read_only"].b;
            a.rows.push_back(std::move(r));
        }
        a.pit_info = ja["pit_info"].type == json::Value::Bool && ja["pit_info"].b;
        if (!a.rows.empty() || a.has_page || a.pit_info)
            out.push_back(std::move(a));
    }
    return out;
}

std::string name_text(const uint8_t *name)
{
    char buf[48] = {};
    if (!swofty::mem::readable(name + 9, sizeof buf - 1))
        return {};
    memcpy(buf, name + 9, sizeof buf - 1);
    for (char &c : buf)
        if (c && (c < 0x20 || c > 0x7e))
            c = '?';
    return buf;
}

bool first_sight(uint32_t hash)
{
    std::lock_guard<std::mutex> g(host().lock);
    auto &seen = host().seen;
    if (seen.size() >= 400 || std::find(seen.begin(), seen.end(), hash) != seen.end())
        return false;
    seen.push_back(hash);
    return true;
}

void on_command(uint32_t hash, const uint8_t *name)
{
    auto press = host().commands.find(hash);
    if (host().trace && (press || first_sight(hash)) && host().traced.fetch_add(1) < 600)
        swofty::log("[mfd] command 0x%08x '%s'%s", hash, name_text(name).c_str(), press ? " (an addon row)" : "");
    if (!press)
        return;
    std::lock_guard<std::mutex> g(host().lock);
    if (press->slot >= host().rows.size())
        return;
    Step s = step(host().rows[press->slot], press->right);
    host().fired.push_back({press->slot, s, press->right});
    host().pending.store(true, std::memory_order_release);
}

void dispatch_hook(void *mgr, uint8_t *msg)
{
    if (msg && swofty::mem::readable(msg, MSG_NAME + 8) && *reinterpret_cast<const uint32_t *>(msg + MSG_TYPE) == MSG_COMMAND) {
        auto *name = *reinterpret_cast<const uint8_t *const *>(msg + MSG_NAME);
        if (name && swofty::mem::readable(name, 4))
            on_command(*reinterpret_cast<const uint32_t *>(name), name);
    }
    host().hook.call<void>(mgr, msg);
}

bool write_row(size_t slot, const Row &r)
{
    std::string at = data_path(slot);
    int32_t on = 1, enabled = r.read_only ? 0 : 1;
    bool ok = frontend::ui_vm_set_path(at + ".text", 0, shown(r).c_str());
    for (uint32_t t = 0; t < TONES; t++) {
        int32_t lit = r.tone == t ? 1 : 0;
        ok = frontend::ui_vm_set_path(at + ".tone_" + TONE_NAMES[t], 1, &lit) && ok;
    }
    ok = frontend::ui_vm_set_path(at + ".visible", 1, &on) && ok;
    ok = frontend::ui_vm_set_path(at + ".enabled", 1, &enabled) && ok;
    return ok;
}

bool write_pit(const PitInfo &p)
{
    std::string at = PIT_DATA;
    int32_t on = p.label.empty() ? 0 : 1;
    bool ok = frontend::ui_vm_set_path(at + ".label", 0, p.label.c_str());
    ok = frontend::ui_vm_set_path(at + ".text", 0, p.value.c_str()) && ok;
    for (uint32_t t = 0; t < TONES; t++) {
        int32_t lit = p.tone == t ? 1 : 0;
        ok = frontend::ui_vm_set_path(at + ".tone_" + TONE_NAMES[t], 1, &lit) && ok;
    }
    ok = frontend::ui_vm_set_path(at + ".visible", 1, &on) && ok;
    return ok;
}

void fire(const Row &r, const Fired &f)
{
    std::string what = f.step.changed
                           ? std::to_string(f.step.old_value) + " -> " + std::to_string(f.step.new_value) + " '" + shown(r) + "'"
                       : f.step.pressed ? "pressed"
                                        : "unchanged";
    swofty::log("[mfd] row %s/%s (slot %zu) %s: %s", r.addon.c_str(), r.id.c_str(), f.slot, f.right ? "right" : "left",
                what.c_str());
    if (!f.step.changed && !f.step.pressed)
        return;
    if (host().classic_wing && r.addon == classic_front_wing::owner && r.id == classic_front_wing::row_id)
        classic_front_wing::adjust(f.right);
    swofty::hud::mfd::events::Row e{};
    e.old_index = f.step.old_value;
    e.new_index = f.step.new_value;
    e.pressed = f.step.pressed ? 1 : 0;
    e.right = f.right ? 1 : 0;
    std::snprintf(e.addon, sizeof e.addon, "%s", r.addon.c_str());
    std::snprintf(e.row, sizeof e.row, "%s", r.id.c_str());
    swofty_core::hooks::events::mfd_row(e);
}

void *registry() { return swofty::game::g_Vm_Registry.address() ? *swofty::game::g_Vm_Registry : nullptr; }

void *stock_list(Page p, std::string &path)
{
    void *reg = registry();
    auto &c = host().calls;
    if (!reg || !c.resolve || !c.empty)
        return nullptr;
    path = list_path(p);
    static const uintptr_t no_base = 0;
    void **h = static_cast<void **>(c.resolve(reg, path.c_str(), &no_base, nullptr));
    if (!h || h == c.empty || !*h)
        return nullptr;
    auto *node = static_cast<uint8_t *>(*h);
    if (!swofty::mem::readable(node + LIST_BEGIN, 2 * sizeof(uintptr_t)))
        return nullptr;
    uintptr_t begin = *reinterpret_cast<uintptr_t *>(node + LIST_BEGIN);
    uintptr_t end = *reinterpret_cast<uintptr_t *>(node + LIST_END);
    return list_count(begin, end) ? node : nullptr;
}

void *page_list(std::string &path)
{
    uintptr_t data = frontend::ui_vm_node_token(PAGE_DATA);
    void *reg = registry();
    if (!data || !reg || !host().list_child)
        return nullptr;
    path = std::string(PAGE_DATA) + "." + PAGE_LIST;
    uint64_t key = frontend::name_hash::djb2(PAGE_LIST);
    void **h = reinterpret_cast<swofty::game::Vm_GetOrCreate_ListChild_t *>(host().list_child)(
        reg, reinterpret_cast<uint8_t *>(data) + 8, reinterpret_cast<const uint32_t *>(&key));
    return h ? *h : nullptr;
}

// Points the addon page list's selection at the entry it starts on, as the game points `current_setting` at its
// first row: the list moves its cursor through that reference, so without it up and down do nothing.
void select_entry(void *reg, void **entry)
{
    auto &c = host().calls;
    uintptr_t data = frontend::ui_vm_node_token(PAGE_DATA);
    if (!c || !data) {
        swofty::log("[mfd] addon page: no selection set (%s)", data ? "VM calls missing" : "no page data");
        return;
    }
    void *parent = reinterpret_cast<uint8_t *>(data) + 8;
    int r = frontend::node_ref::bind(
        entry, c.empty, [&](void *handle) { return c.set_ref(reg, parent, PAGE_SELECTION, handle, 1); },
        [&](void *released) { c.release(reg, released); });
    swofty::log("[mfd] addon page selection %s.%s: %s", PAGE_DATA, PAGE_SELECTION, frontend::node_ref::describe(r));
}

void add_entries(Page p, void *list, const std::vector<Row> &rows)
{
    void *reg = registry();
    if (!reg || !host().child)
        return;
    auto *parent = static_cast<uint8_t *>(list) + 8;
    std::optional<size_t> start = p == Page::addon ? first_selectable(rows, p) : std::nullopt;
    void **start_entry = nullptr;
    size_t added = 0;
    for (size_t k = 0; k < rows.size(); k++) {
        if (rows[k].page != p)
            continue;
        uint32_t hash = frontend::name_hash::djb2(entry_name(k).c_str());
        void **h = reinterpret_cast<Child_t *>(host().child)(reg, parent, &hash);
        if (!h || !*h)
            continue;
        if (start == k)
            start_entry = h;
        auto *entry = static_cast<uint8_t *>(*h) + 8;
        uint8_t on = 1, enabled = rows[k].read_only ? 0 : 1;
        if (swofty::game::Vm_Set_Bool.address()) {
            swofty::game::Vm_Set_Bool(reg, entry, "visible", &on, 1);
            swofty::game::Vm_Set_Bool(reg, entry, "enabled", &enabled, 1);
        }
        added++;
    }
    swofty::log("[mfd] %s: %zu addon row(s) added to its settings list", p == Page::addon ? "addon page" : panel(p), added);
    if (start_entry)
        select_entry(reg, start_entry);
}

void tick_lists(const std::vector<Row> &rows)
{
    Host &h = host();
    for (Page p : {Page::pit_settings, Page::car_settings, Page::addon}) {
        bool any = false;
        for (auto &r : rows)
            any = any || r.page == p;
        if (!any)
            continue;
        size_t i = size_t(p);
        std::string path;
        void *list = p == Page::addon ? page_list(path) : stock_list(p, path);
        if (!list || list == h.lists[i]) {
            h.lists[i] = list;
            continue;
        }
        h.lists[i] = list;
        if (!h.list_told[i]) {
            h.list_told[i] = true;
            swofty::log("[mfd] %s settings list at %s", p == Page::addon ? "addon page" : panel(p), path.c_str());
        }
        add_entries(p, list, rows);
    }
}

void tick_rows()
{
    Host &h = host();
    if (h.rows.empty() && !h.pit_on)
        return;
    uint64_t now = GetTickCount64();
    if (now >= h.next_check) {
        h.next_check = now + 250;
        uintptr_t e = frontend::ui_vm_epoch();
        if (e && e != h.epoch) {
            h.epoch = e;
            std::lock_guard<std::mutex> g(h.lock);
            for (auto &r : h.rows)
                r.dirty = true;
            h.pit.dirty = h.pit_on;
            h.lists[0] = h.lists[1] = h.lists[2] = nullptr;
            h.pending.store(true, std::memory_order_release);
        }
        if (h.child) {
            std::vector<Row> rows;
            {
                std::lock_guard<std::mutex> g(h.lock);
                rows = h.rows;
            }
            tick_lists(rows);
        }
    }
    if (!h.pending.exchange(false, std::memory_order_acq_rel))
        return;
    std::vector<Fired> fired;
    std::vector<std::pair<size_t, Row>> writes, after;
    std::optional<PitInfo> pit;
    {
        std::lock_guard<std::mutex> g(h.lock);
        fired.swap(h.fired);
        if (h.pit.dirty) {
            pit = h.pit;
            h.pit.dirty = false;
        }
        for (size_t k = 0; k < h.rows.size(); k++)
            if (h.rows[k].dirty) {
                writes.push_back({k, h.rows[k]});
                h.rows[k].dirty = false;
            }
        for (auto &f : fired)
            after.push_back({f.slot, h.rows[f.slot]});
    }
    for (auto &[k, r] : writes)
        if (!write_row(k, r)) {
            if (h.failed_told++ < 8)
                swofty::log("[mfd] row %s/%s: writing %s did not resolve yet; retrying", r.addon.c_str(), r.id.c_str(),
                            data_path(k).c_str());
            std::lock_guard<std::mutex> g(h.lock);
            h.rows[k].dirty = true;
            h.epoch = 0;
        }
    if (pit && !write_pit(*pit)) {
        if (h.failed_told++ < 8)
            swofty::log("[mfd] pit info: writing %s did not resolve yet; retrying", PIT_DATA);
        std::lock_guard<std::mutex> g(h.lock);
        h.pit.dirty = true;
        h.epoch = 0;
    }
    for (size_t i = 0; i < fired.size(); i++)
        fire(after[i].second, fired[i]);
}

template <class F> int call(const void *from, const char *row, F &&fn)
{
    std::string dll, addon = settings_addon(from, dll);
    if (!row || !*row)
        return SWOFTY_MFD_NO_ROW;
    Host &h = host();
    std::lock_guard<std::mutex> g(h.lock);
    Row *r = find(h.rows, addon, row);
    if (!r)
        return SWOFTY_MFD_NO_ROW;
    int rc = fn(*r);
    if (r->dirty)
        h.pending.store(true, std::memory_order_release);
    return rc;
}

int api_value(const char *row, uint32_t *index)
{
    return call(__builtin_return_address(0), row, [&](Row &r) {
        if (index)
            *index = r.value;
        return int(OK);
    });
}

int api_set_value(const char *row, uint32_t index)
{
    return call(__builtin_return_address(0), row, [&](Row &r) { return set_value(r, index); });
}

int api_set_text(const char *row, const char *text)
{
    return call(__builtin_return_address(0), row, [&](Row &r) { return text ? set_text(r, text) : int(BAD_VALUE); });
}

int api_set_tone(const char *row, uint32_t tone)
{
    return call(__builtin_return_address(0), row, [&](Row &r) { return set_tone(r, tone); });
}

int api_set_pit_info(const char *label, const char *value, uint32_t tone)
{
    std::string dll, addon = settings_addon(__builtin_return_address(0), dll);
    if (!label || !value)
        return BAD_VALUE;
    Host &h = host();
    std::lock_guard<std::mutex> g(h.lock);
    if (!h.pit_on || !pit_info_declared(h.addons, addon))
        return NO_ROW;
    int rc = set_pit_info(h.pit, label, value, tone);
    if (h.pit.dirty)
        h.pending.store(true, std::memory_order_release);
    return rc;
}

const SwoftyMfd table = {sizeof(SwoftyMfd), SWOFTY_MFD_VERSION, api_value,       api_set_value,
                         api_set_text,      api_set_tone,       api_set_pit_info};

}

void setup()
{
    char trace[8] = {};
    host().trace = GetEnvironmentVariableA("SWOFTY_MFD_ROWS_TRACE", trace, sizeof trace) && trace[0] == '1';
    auto addons = parse(runtime::settings_json_text());
    auto rows = select(addons);
    bool pit_on = false;
    for (auto &a : addons)
        pit_on = pit_on || (a.enabled && a.pit_info);
    {
        std::lock_guard<std::mutex> g(host().lock);
        host().addons = addons;
        host().pit_on = pit_on;
    }
    if (pit_on)
        swofty::log("[mfd] the pit graphics have an info line (hud.pit_info)");
    if (rows.empty() && !host().trace)
        return;
    {
        std::lock_guard<std::mutex> g(host().lock);
        host().rows = rows;
        host().commands = Commands(rows.size());
    }
    for (size_t k = 0; k < rows.size(); k++)
        swofty::log("[mfd] row slot %zu: %s/%s on %s, %zu value(s), starts on %u%s", k, rows[k].addon.c_str(), rows[k].id.c_str(),
                    rows[k].page == Page::pit_settings   ? "pit_settings"
                    : rows[k].page == Page::car_settings ? "car_settings"
                                                         : "addon",
                    rows[k].values.size(), rows[k].value, rows[k].read_only ? ", read only" : "");
    if (!runtime::verified_build()) {
        swofty::log("[mfd] %zu addon row(s): this build is not one whose binding dispatcher is proven; the player "
                    "cannot change them",
                    rows.size());
        return;
    }
    uintptr_t at = runtime::find(S_DISPATCH, "MFD rows", "mfd");
    if (!at || !swofty::mem::in_image(at)) {
        swofty::log("[mfd] %zu addon row(s): the binding dispatcher did not resolve; the player cannot change them", rows.size());
        return;
    }
    auto r = safetyhook::InlineHook::create(reinterpret_cast<void *>(at), reinterpret_cast<void *>(&dispatch_hook));
    if (!r) {
        swofty::log("[mfd] %zu addon row(s): the hook on the binding dispatcher failed; the player cannot change them",
                    rows.size());
        return;
    }
    host().hook = std::move(*r);
    host().classic_wing = find(rows, classic_front_wing::owner, classic_front_wing::row_id) && classic_front_wing::start();
    std::string missing;
    host().list_child = runtime::resolve_or_note("Vm_GetOrCreate_ListChild", missing);
    if (!missing.empty())
        swofty::log("[mfd] the addon page's list cannot be built: %s did not resolve", missing.c_str());
    host().calls = frontend::node_calls::load();
    if (!host().calls.resolve || !host().calls.empty)
        swofty::log("[mfd] Vm_Resolve_RegistryNode or k_Vm_EmptyNodeHandle did not resolve: the rows show on the pit and "
                    "car settings pages, but up and down cannot reach them");
    uintptr_t child = runtime::find(S_CHILD, "MFD rows", "mfd");
    if (child && swofty::mem::in_image(child))
        host().child = child;
    else
        swofty::log("[mfd] Vm_GetOrCreate_ChildNode did not resolve: the rows show on the pit and car settings pages, "
                    "but up and down cannot reach them");
    swofty::log("[mfd] %zu addon row(s); binding dispatcher at base+0x%llx%s", rows.size(),
                (unsigned long long)(at - swofty::api->module_base()), host().trace ? ", tracing commands" : "");
}

bool set_classic_wing_text(const char *text)
{
    Host &h = host();
    std::lock_guard<std::mutex> g(h.lock);
    Row *row = find(h.rows, classic_front_wing::owner, classic_front_wing::row_id);
    if (!row || set_text(*row, text) != OK)
        return false;
    if (row->dirty)
        h.pending.store(true, std::memory_order_release);
    return true;
}

void tick()
{
    if (host().classic_wing)
        classic_front_wing::tick();
    tick_rows();
}

}

namespace runtime {

void mfd_rows_setup() { frontend::mfd_rows::setup(); }

void mfd_rows_tick() { frontend::mfd_rows::tick(); }

}

extern "C" __declspec(dllexport) const SwoftyMfd *SwoftyCoreMfd(void) { return &frontend::mfd_rows::table; }
