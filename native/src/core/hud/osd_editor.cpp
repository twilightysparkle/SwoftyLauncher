#include "core/hud/osd_editor.hpp"

#include "core/hud/osd_editor_layouts.hpp"
#include "core/hud/osd_editor_live.hpp"
#include "core/hud/slots.hpp"
#include "core/hud/slots_logic.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/files.hpp"
#include "core/runtime/runtime.hpp"
#include "core/runtime/settings.hpp"
#include "core/runtime/shared_functions.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/game.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <algorithm>
#include <atomic>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <unordered_map>

extern "C" const SwoftyGameAssets *SwoftyCoreGameAssets(void);

namespace hud::osd {

namespace {

namespace sl = hud::slots;

constexpr const char *UNKNOWN_SOURCE = "?";

constexpr uint32_t CMD_DISCARD = 0xbc8ddf10u, CMD_SAVE = 0x28166c05u;
constexpr uintptr_t VM_DATA = 0x290;
// The view model's root node (the parent of its bindings; the handle is at +8) and the customisation data's custom flag.
// The editor's Back asks to save only when the root's editing_changes_made is true (the screen's
// back_confirm_changes_check reads it; the game's own controls set it), and Save writes hud_customisation.xml only when
// the flag is set, else it deletes the file (Reset to defaults clears it). Both checked on Steam 26566308: the
// OnScreenActivated bindings take the parent from [vm+0x5b8]+8, and LeaveScreen's save tests byte [data+0x698].
constexpr uintptr_t VM_ROOT = 0x5b8, DATA_CUSTOM = 0x698;
constexpr const char *CHANGES_MADE = "editing_changes_made";
constexpr uintptr_t DEFAULTS_MAP = 0x538;
constexpr uintptr_t ELEMENT = 0xf0, ELEMENT_NAME = 0x8, ELEMENTS_BEGIN = 0x8, ELEMENTS_END = 0x10;
constexpr uintptr_t NESTR_CHARS = 9;
constexpr uintptr_t L_NAME = 0x0, L_LABEL = 0x8;
constexpr size_t MAX_ELEMENTS = 4096;
constexpr ULONGLONG SAVE_DELAY_MS = 1500, PLACE_WAIT_MS = 1500;
constexpr uint32_t APPLY_ALL = 0xffffffffu;

const runtime::Sig S_SELECT{"Hud_HudCust_Select_Layout", "41 57 41 56 56 57 55 53 48 81 EC 58 04 00 00", 0x1c11670};
const runtime::Sig S_ACTIVATED{"Game_HudCustomisationViewModel_OnScreenActivated",
                               "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC D8 00 00 00 C5 F8 29 B4 24 C0 00 00 00 48 89 CE "
                               "48 8B 05",
                               0x1c0e650};
const runtime::Sig S_COMMAND{"Game_HudCustomisation_LeaveScreen",
                             "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC F8 00 00 00 48 8B 02 48 85 C0 0F 84 ?? ?? ?? ?? 48 "
                             "89 CE 8B 00 3D 22 B3 EB 0A",
                             0x1c10810};
const runtime::Sig S_APPLY{"Game_HudCustomisation_ApplyData", "41 57 41 56 41 55 41 54 56 57 55 53 48 83 EC 58 89 D7 48 89 CE",
                           0x380fe20};
const runtime::Sig S_DYNAMIC{"Game_Read_MfdConfig",
                             "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC 88 01 00 00 C5 78 29 84 24 70 01 00 00 C5 F8 29 BC 24 "
                             "60 01 00 00 C5 F8 29 B4 24 50 01 00 00 44 89 CB",
                             0x14c7cd0};
const runtime::Sig S_SET_INT{
    "Ne_Property_SetS32IfChanged",
    "41 56 56 57 55 53 48 81 EC 20 03 00 00 F6 41 26 01 0F 85 ?? ?? ?? ?? 44 89 CB 44 89 C7 49 89 D6 48 89 "
    "CE 48 8B 49 58 48 8B 01 FF 50 38 84 DB 75 0D 8B 08 B0",
    0x972de0};

const runtime::Sig S_BROADCAST{"Vm_BindingMsg_BroadcastItems",
                               "41 57 41 56 56 57 53 48 83 EC 50 48 8B 99 C8 06 00 00 4C 8B B1 D0 06 00 00 4C 39 F3 74 ?? 48 89 "
                               "CE 4C 8D 3D",
                               0x1c1cc10};

struct Mem {
    bool readable(uintptr_t a, size_t n) const { return swofty::mem::readable(a, n); }
    uintptr_t translate(uintptr_t a) const { return a; }
};

using Select_t = uint64_t (*)(void *, int);
using Apply_t = void (*)(void *, uint32_t);
using Activated_t = void (*)(void *);
using Command_t = void *(*)(void *, void *);
using Elements_t = uintptr_t (*)(uintptr_t);
using SetInt_t = void (*)(void *, const int32_t *, uint64_t, uint64_t);
using Dispatch_t = uint64_t (*)(void *, void *);

struct GamePath {
    swofty::game::NeStr *root = nullptr;
    void *spare = nullptr;
    swofty::game::NeStr *parts[PATH_MAX_PARTS] = {};
    uint64_t count = 0;
};
static_assert(sizeof(GamePath) == PATH_SIZE);
constexpr uintptr_t NODE_FLAGS = 0x26;
constexpr ULONGLONG REAPPLY_MS = 250, START_POLL_MS = 100, START_WINDOW_MS = 3000;

struct StartWatch {
    bool on = false;
    uintptr_t dynamic = 0;
    ULONGLONG next = 0, active_since = 0;
    size_t started = 0;
};

using Elem = ElementKey;
constexpr uintptr_t C_DATA = 0x68;
constexpr float MASK_OPACITY = 0.0f;

struct Pending {
    std::string comp;
    float ux = 0, uy = 0;
    ULONGLONG until = 0;
};

struct Flow {
    std::mutex lock;
    Model model;
    std::vector<Cmd> cmds;
    std::atomic<bool> open{false};
    std::atomic<void *> vm{nullptr};
    std::atomic<uint32_t> leave{0};
    safetyhook::InlineHook activated, command;
    Select_t select = nullptr;
    Apply_t apply = nullptr;
    bool hooked = false, ticking = false;

    bool was_open = false, loaded = false, dirty = false;
    bool placed = false, changed = false, told_placed = false, placed_why_logged = false;
    std::atomic<bool> activated_again{false};
    std::atomic<int> custom_at_open{-1};
    ULONGLONG save_after = 0;
    Library lib, at_open;
    uint64_t lib_serial = 1;
    std::vector<Elem> elems;
    Links links;
    std::unordered_map<std::string, Source> sources;
    uintptr_t elems_from = 0, elems_to = 0;
    std::vector<Pending> pending;
    std::string note;
    ULONGLONG note_at = 0;
    std::wstring file;
    bool told_open = false;
    SessionComponents sessions;
    std::atomic<int> sessions_state{0};
    History history;
    std::array<Places, PROFILES> base, opened;
    std::array<size_t, PROFILES> saved{};

    safetyhook::InlineHook dynamic;
    SetInt_t set_int = nullptr;
    bool live_off = false;
    std::mutex live_lock;
    LiveHud live;
    std::string live_why;
    ULONGLONG reapply_at = 0;
    Dispatch_t dispatch = nullptr;
    uintptr_t msg_vt = 0;
    StartWatch start;

    safetyhook::InlineHook apply_inline;
    std::mutex mask_lock;
    bool masking = false;
    HiddenKeys masked;
    std::atomic<uintptr_t> ctrl_vt{0};
    std::atomic<bool> game_applied{false};
};

thread_local bool in_frame = false;

struct InFrame {
    InFrame() { in_frame = true; }
    ~InFrame() { in_frame = false; }
};

Flow &flow()
{
    static Flow *f = new Flow;
    return *f;
}

void tell(Flow &fl, const std::string &what)
{
    fl.note = what;
    fl.note_at = GetTickCount64();
    swofty::log("[osd-editor] %s", what.c_str());
}

std::string nestr(const sl::Reader<Mem> &r, uintptr_t s)
{
    if (!s)
        return {};
    char buf[128] = {};
    uintptr_t at = s + NESTR_CHARS;
    size_t n = 0;
    while (n + 1 < sizeof buf) {
        char c = 0;
        if (!r.get(at + n, c) || !c)
            break;
        buf[n++] = c;
    }
    return std::string(buf, n);
}

std::wstring layer_file()
{
    std::wstring root = runtime::files_root();
    if (root.empty())
        return {};
    if (root.back() != L'\\')
        root += L'\\';
    std::wstring dir = root + L"hud\\";
    CreateDirectoryW(dir.c_str(), nullptr);
    return dir + L"osd-layers.json";
}

void load(Flow &fl)
{
    if (fl.loaded)
        return;
    fl.loaded = true;
    fl.file = layer_file();
    std::string text = fl.file.empty() ? std::string() : runtime::read_file(fl.file, size_t(4) << 20);
    if (text.empty()) {
        swofty::log("[osd-editor] no preset layers yet (%s)", runtime::narrow(fl.file).c_str());
        return;
    }
    std::string why;
    Library lib;
    if (!from_json(text, lib, why)) {
        swofty::log("[osd-editor] %s is not a preset layer file (%s); starting with none", runtime::narrow(fl.file).c_str(),
                    why.c_str());
        return;
    }
    fl.lib = std::move(lib);
    size_t layers = 0;
    for (const Profile &p : fl.lib.profiles)
        layers += p.layers.size();
    swofty::log("[osd-editor] loaded %zu preset(s) and %zu layer(s) from %s", fl.lib.presets.size(), layers,
                runtime::narrow(fl.file).c_str());
}

void save(Flow &fl)
{
    fl.dirty = false;
    if (fl.file.empty())
        return;
    if (!runtime::write_file(fl.file, to_json(fl.lib)))
        swofty::log("[osd-editor] writing %s failed (error %lu)", runtime::narrow(fl.file).c_str(), GetLastError());
}

void changed(Flow &fl)
{
    fl.lib_serial++;
    fl.dirty = true;
    fl.save_after = GetTickCount64() + SAVE_DELAY_MS;
}

void want_sessions(Flow &fl);
void unmask(Flow &fl, uintptr_t data, const char *why);

void activated_hook(void *vm)
{
    Flow &fl = flow();
    fl.vm.store(vm, std::memory_order_release);
    want_sessions(fl);
    runtime::ui_slots_menu_opened();
    fl.activated.call<void>(vm);
    fl.activated_again.store(true, std::memory_order_release);
}

void *command_hook(void *vm, void *msg)
{
    Flow &fl = flow();
    fl.vm.store(vm, std::memory_order_release);
    uintptr_t name = 0;
    uint32_t hash = 0;
    if (msg && swofty::mem::readable(msg, 8)) {
        name = *static_cast<uintptr_t *>(msg);
        if (name && swofty::mem::readable(name, 4))
            hash = *reinterpret_cast<uint32_t *>(name);
    }
    if (hash == CMD_DISCARD || hash == CMD_SAVE) {
        fl.leave.store(hash, std::memory_order_release);
        uintptr_t data = 0;
        if (vm && swofty::mem::readable(reinterpret_cast<uintptr_t>(vm) + VM_DATA, sizeof(uintptr_t)))
            data = *reinterpret_cast<uintptr_t *>(reinterpret_cast<uintptr_t>(vm) + VM_DATA);
        unmask(fl, data, hash == CMD_SAVE ? "the editor saves" : "the editor discards");
        int custom = fl.custom_at_open.load(std::memory_order_acquire);
        if (hash == CMD_DISCARD && custom >= 0 && data && swofty::mem::readable(data + DATA_CUSTOM, 1))
            *reinterpret_cast<uint8_t *>(data + DATA_CUSTOM) = uint8_t(custom);
    }
    return fl.command.call<void *>(vm, msg);
}

uint64_t dynamic_hook(void *dynamic, void *path, void *ctx, char attach_only)
{
    Flow &fl = flow();
    auto d = reinterpret_cast<uintptr_t>(dynamic);
    Mem m;
    sl::Reader<Mem> r{m};
    LivePath p;
    if (is_live_hud(d, reinterpret_cast<uintptr_t>(ctx), attach_only != 0) &&
        read_path(r, reinterpret_cast<uintptr_t>(path), p)) {
        {
            std::lock_guard<std::mutex> g(fl.live_lock);
            fl.live.dynamic = d;
            fl.live.ctx = reinterpret_cast<uintptr_t>(ctx);
            fl.live.dynamic_vt = r.ptr(d);
            fl.live.screen_vt = r.ptr(d - LIVE_DYNAMIC);
            fl.live.serial = runtime::session_serial();
            fl.live.session = p;
            fl.live.shown = p;
        }
        swofty::log("[osd-editor] the HUD screen built its layout from %s", p.text().c_str());
    } else if (attach_only && read_path(r, reinterpret_cast<uintptr_t>(path), p)) {
        swofty::log("[osd-editor] the HUD editor's own layout is %s", p.text().c_str());
    }
    return fl.dynamic.call<uint64_t>(dynamic, path, ctx, attach_only);
}

void refresh_elements(Flow &fl, const sl::Reader<Mem> &r, uintptr_t data)
{
    uintptr_t vt = r.ptr(data);
    uintptr_t fn = vt ? r.ptr(vt + 8) : 0;
    if (!fn || !swofty::mem::in_image(fn))
        return;
    uintptr_t list = reinterpret_cast<Elements_t>(fn)(data);
    uintptr_t b = list ? r.ptr(list + ELEMENTS_BEGIN) : 0, e = list ? r.ptr(list + ELEMENTS_END) : 0;
    if (!b || e <= b || (e - b) % ELEMENT || (e - b) / ELEMENT > MAX_ELEMENTS)
        return;
    if (b == fl.elems_from && e == fl.elems_to && !fl.elems.empty())
        return;
    fl.elems.clear();
    for (uintptr_t at = b; at < e; at += ELEMENT) {
        Elem el;
        if (!r.get(at, el.key))
            continue;
        el.comp = after_prefix(nestr(r, r.ptr(at + ELEMENT_NAME)), COMPONENT_LABEL);
        if (el.comp.empty())
            continue;
        el.profile = profile_of_key(el.key, el.comp);
        if (el.profile >= 0)
            fl.elems.push_back(std::move(el));
    }
    fl.elems_from = b;
    fl.elems_to = e;
    fl.sources.clear();
    const std::vector<SettingsAddonName> addons = settings_addon_names();
    for (const Elem &el : fl.elems) {
        if (!addon_slot(el.comp))
            continue;
        int at = sl::owner_of(el.comp, addons);
        fl.sources[el.comp] =
            at < 0 ? Source{UNKNOWN_SOURCE, "Another add-on"} : Source{addons[size_t(at)].id, addons[size_t(at)].name};
    }
    swofty::log("[osd-editor] %zu HUD editor elements across %d session layouts, %zu of them from addons", fl.elems.size(),
                PROFILES, fl.sources.size());
}

void refresh_links(Flow &fl, const sl::Reader<Mem> &r, uintptr_t data)
{
    Links now = links_of(r.linked(data), fl.elems);
    if (now == fl.links)
        return;
    fl.links = std::move(now);
    std::unordered_map<uint32_t, const Elem *> named;
    for (const Elem &e : fl.elems)
        named[e.key] = &e;
    for (const Elem &e : fl.elems) {
        auto it = fl.links.of.find(e.key);
        if (it == fl.links.of.end())
            continue;
        std::string with;
        for (uint32_t k : it->second) {
            auto f = named.find(k);
            with += (with.empty() ? "" : ", ") + (f != named.end() ? f->second->comp : std::to_string(k));
        }
        swofty::log("[osd-editor] %s in %s is placed together with %s", e.comp.c_str(), kProfiles[e.profile].layout,
                    with.c_str());
    }
}

void read_map(const sl::Reader<Mem> &r, uintptr_t data, uintptr_t map, std::unordered_map<uint32_t, uintptr_t> &out)
{
    out.clear();
    uintptr_t entries = r.ptr(data + map + sl::MAP_ENTRIES), info = r.ptr(data + map + sl::MAP_INFO);
    if (!entries || info <= entries || (info - entries) % sl::ENTRY || (info - entries) / sl::ENTRY > sl::MAX_ENTRIES)
        return;
    size_t n = (info - entries) / sl::ENTRY;
    for (size_t i = 0; i < n; i++) {
        uint8_t used = 0;
        uint32_t k = 0;
        uintptr_t at = entries + i * sl::ENTRY;
        if (r.get(info + i, used) && used && r.get(at, k))
            out[k] = at;
    }
}

bool read_place(const sl::Reader<Mem> &r, uintptr_t at, Place &p)
{
    uint8_t on = 1;
    if (!r.get(at + sl::E_X, p.x) || !r.get(at + sl::E_Y, p.y) || !r.get(at + sl::E_ENABLED, on) ||
        !r.get(at + sl::E_OPACITY, p.opacity) || !r.get(at + sl::E_SCALE, p.scale))
        return false;
    p.enabled = on != 0;
    return true;
}

// Writes a place into the live map; true when written. One that changes what was there marks the flow placed.
bool write_place(Flow &fl, uintptr_t at, const Place &p)
{
    if (!at || !swofty::mem::readable(at, sl::ENTRY))
        return false;
    Mem m;
    Place was;
    if (!read_place(sl::Reader<Mem>{m}, at, was) || !same(was, p))
        fl.placed = true;
    *reinterpret_cast<float *>(at + sl::E_X) = p.x;
    *reinterpret_cast<float *>(at + sl::E_Y) = p.y;
    *reinterpret_cast<uint8_t *>(at + sl::E_ENABLED) = p.enabled ? 1 : 0;
    *reinterpret_cast<float *>(at + sl::E_OPACITY) = p.opacity;
    *reinterpret_cast<float *>(at + sl::E_SCALE) = p.scale;
    return true;
}

bool stop_masking(Flow &fl, const char *why)
{
    std::lock_guard<std::mutex> g(fl.mask_lock);
    if (!fl.masking)
        return false;
    fl.masking = false;
    size_t n = fl.masked.stock.size() + fl.masked.slots.size();
    fl.masked = HiddenKeys{};
    if (n)
        swofty::log("[osd-editor] %zu hidden element(s) show again: %s", n, why);
    return n != 0;
}

size_t apply_everywhere(Flow &fl, uintptr_t data)
{
    Mem m;
    sl::Reader<Mem> r{m};
    uintptr_t vt = fl.ctrl_vt.load(std::memory_order_acquire);
    uintptr_t b = r.ptr(data + sl::LISTENERS), e = r.ptr(data + sl::LISTENERS_END);
    if (!fl.apply || !vt || !b || e <= b || (e - b) / sl::LISTENER > 64)
        return 0;
    std::vector<uintptr_t> ctrls;
    for (uintptr_t at = b; at < e; at += sl::LISTENER) {
        uintptr_t ctrl = r.ptr(at + 8);
        if (ctrl && r.ptr(ctrl) == vt && r.ptr(ctrl + C_DATA) == data)
            ctrls.push_back(ctrl);
    }
    for (uintptr_t ctrl : ctrls)
        fl.apply(reinterpret_cast<void *>(ctrl), APPLY_ALL);
    return ctrls.size();
}

// Tells the game its HUD changed after the editor moved, resized, showed or removed an element, as the game's own
// controls do, so Back asks to save and Save writes hud_customisation.xml. Without it a mouse edit lasted only until
// the HUD reloaded the file. The custom flag goes up on every change (Reset to defaults lowers it; Discard puts back
// the value from the editor's opening). editing_changes_made goes up once a visit, and again when the screen activates
// anew after a change, which lowers it.
void tell_placed(Flow &fl, uintptr_t data, bool placed_now)
{
    namespace g = swofty::game;
    if (placed_now && swofty::mem::readable(data + DATA_CUSTOM, 1))
        *reinterpret_cast<uint8_t *>(data + DATA_CUSTOM) = 1;
    if (fl.told_placed)
        return;
    auto vm = reinterpret_cast<uintptr_t>(fl.vm.load(std::memory_order_acquire));
    Mem m;
    sl::Reader<Mem> r{m};
    uintptr_t root = vm ? r.ptr(vm + VM_ROOT) : 0;
    const char *why = !vm                                                        ? "no view model"
                      : r.ptr(vm + VM_DATA) != data                              ? "the view model is stale"
                      : !root                                                    ? "the view model has no root node"
                      : !g::Vm_Set_Bool.address() || !g::g_Vm_Registry.address() ? "Vm_Set_Bool did not resolve"
                                                                                 : nullptr;
    if (!why) {
        uint8_t yes = 1;
        auto *handle =
            static_cast<void **>(g::Vm_Set_Bool(*g::g_Vm_Registry, reinterpret_cast<void *>(root + 8), CHANGES_MADE, &yes, 1));
        auto *empty = reinterpret_cast<void **>(swofty::api->resolve("k_Vm_EmptyNodeHandle"));
        void *node = handle && handle != empty && swofty::mem::readable(handle, sizeof(void *)) ? *handle : nullptr;
        if (!node || !swofty::mem::readable(node, NODE_FLAGS + 1) || (static_cast<uint8_t *>(node)[NODE_FLAGS] & 1))
            why = "the game refused the write";
    }
    if (why) {
        if (!fl.placed_why_logged)
            swofty::log("[osd-editor] can't tell the game the HUD changed (%s); Back leaves without asking to save", why);
        fl.placed_why_logged = true;
        return;
    }
    fl.told_placed = true;
    swofty::log("[osd-editor] told the game the HUD changed (%s): Back asks to save it", CHANGES_MADE);
}

void unmask(Flow &fl, uintptr_t data, const char *why)
{
    if (!stop_masking(fl, why) || !data)
        return;
    size_t n = apply_everywhere(fl, data);
    swofty::log("[osd-editor] the HUD customisation applied again on %zu controller(s) with the hidden elements' own opacity", n);
}

void apply_hook(void *ctrl, uint32_t mask)
{
    Flow &fl = flow();
    std::vector<uint32_t> keys;
    {
        std::lock_guard<std::mutex> g(fl.mask_lock);
        if (fl.masking)
            keys = fl.masked.stock;
    }
    Mem m;
    sl::Reader<Mem> r{m};
    uintptr_t data = keys.empty() ? 0 : r.ptr(reinterpret_cast<uintptr_t>(ctrl) + C_DATA);
    if (!data || !r.editor(data)) {
        fl.apply_inline.call<void>(ctrl, mask);
        return;
    }
    if (!in_frame) {
        fl.game_applied.store(true, std::memory_order_release);
        fl.apply_inline.call<void>(ctrl, mask);
        return;
    }
    std::unordered_map<uint32_t, uintptr_t> map;
    read_map(r, data, sl::MAP, map);
    std::vector<std::pair<uint32_t, float>> kept;
    for (uint32_t k : keys) {
        auto it = map.find(k);
        float o = 0;
        if (it == map.end() || !r.get(it->second + sl::E_OPACITY, o))
            continue;
        kept.push_back({k, o});
        *reinterpret_cast<float *>(it->second + sl::E_OPACITY) = MASK_OPACITY;
    }
    fl.apply_inline.call<void>(ctrl, mask);
    read_map(r, data, sl::MAP, map);
    for (const auto &[k, o] : kept) {
        auto it = map.find(k);
        if (it != map.end() && swofty::mem::readable(it->second, sl::ENTRY))
            *reinterpret_cast<float *>(it->second + sl::E_OPACITY) = o;
    }
}

struct View {
    std::unordered_map<uint32_t, uintptr_t> live, defs;
    std::array<Places, PROFILES> live_places, def_places, base_places;
    std::array<std::unordered_map<std::string, uintptr_t>, PROFILES> at;
};

DWORD WINAPI read_sessions(void *)
{
    Flow &fl = flow();
    ULONGLONG t0 = GetTickCount64();
    const SwoftyGameAssets *ga = SwoftyCoreGameAssets();
    size_t len = 0;
    std::string bytes, why;
    if (!ga || !ga->available())
        why = "the game assets are unavailable";
    else if (ga->read(LAYOUTS_URI, SWOFTY_GAME_ALL_FRAGMENTS, nullptr, 0, &len) != SWOFTY_TOO_SMALL || !len)
        why = "hud_layouts.uidl is not in the game's archives";
    else {
        bytes.resize(len);
        if (ga->read(LAYOUTS_URI, SWOFTY_GAME_ALL_FRAGMENTS, bytes.data(), bytes.size(), &len) != SWOFTY_ASSET_OK)
            why = "hud_layouts.uidl could not be read";
        else
            fl.sessions = session_components(bytes, why);
    }
    if (!fl.sessions.known) {
        swofty::log("[osd-editor] %s; every tab lists each element the game's layout has", why.c_str());
    } else {
        std::string counts;
        for (int p = 0; p < PROFILES; p++)
            counts += std::string(p ? ", " : "") + kProfiles[p].layout + " " + std::to_string(fl.sessions.of[size_t(p)].size());
        swofty::log("[osd-editor] session layouts from hud_layouts.uidl: %s components (%llu ms)", counts.c_str(),
                    (unsigned long long)(GetTickCount64() - t0));
    }
    fl.sessions_state.store(2, std::memory_order_release);
    return 0;
}

void want_sessions(Flow &fl)
{
    int expect = 0;
    if (!fl.sessions_state.compare_exchange_strong(expect, 1))
        return;
    HANDLE t = CreateThread(nullptr, 0, read_sessions, nullptr, 0, nullptr);
    if (t)
        CloseHandle(t);
    else
        fl.sessions_state.store(2, std::memory_order_release);
}

bool in_session(const Flow &fl, const Elem &e)
{
    if (fl.links.follows(e.key))
        return false;
    if (fl.sessions_state.load(std::memory_order_acquire) != 2 || fl.sessions.has(e.profile, e.comp))
        return true;
    auto it = fl.links.of.find(e.key);
    return it != fl.links.of.end() && std::any_of(fl.elems.begin(), fl.elems.end(), [&](const Elem &f) {
               return std::count(it->second.begin(), it->second.end(), f.key) && fl.sessions.has(f.profile, f.comp);
           });
}

void read_view(Flow &fl, const sl::Reader<Mem> &r, uintptr_t data, View &v)
{
    read_map(r, data, sl::MAP, v.live);
    read_map(r, data, DEFAULTS_MAP, v.defs);
    for (const Elem &e : fl.elems) {
        if (!in_session(fl, e))
            continue;
        auto l = v.live.find(e.key);
        if (l == v.live.end())
            continue;
        Place lp, dp;
        if (!read_place(r, l->second, lp))
            continue;
        auto d = v.defs.find(e.key);
        if (d == v.defs.end() || !read_place(r, d->second, dp))
            dp = lp;
        v.live_places[size_t(e.profile)][e.comp] = lp;
        v.def_places[size_t(e.profile)][e.comp] = dp;
        v.at[size_t(e.profile)][e.comp] = l->second;
        const Places &base = fl.base[size_t(e.profile)];
        auto b = base.find(e.comp);
        v.base_places[size_t(e.profile)][e.comp] = b != base.end() ? b->second : dp;
    }
}

// The game's entry for each of `reads`' slots in every session layout that has one, as slots::pick reads them.
std::array<Places, PROFILES> slot_entries(const sl::Reader<Mem> &r, const View &v,
                                          const std::map<std::string, sl::Default> &reads)
{
    std::array<Places, PROFILES> out;
    for (const auto &[comp, def] : reads)
        for (int p = 0; p < PROFILES; p++) {
            auto at = v.live.find(element_key(kProfiles[p].layout, comp));
            Place place;
            if (at != v.live.end() && read_place(r, at->second, place))
                out[size_t(p)][comp] = place;
        }
    return out;
}

// Places an element and the ones the game links to it; true when written.
bool place_element(Flow &fl, const View &v, int profile, const std::string &comp, const Place &p)
{
    auto at = v.at[size_t(profile)].find(comp);
    if (at == v.at[size_t(profile)].end())
        return false;
    Mem m;
    sl::Reader<Mem> r{m};
    Place was;
    bool read = read_place(r, at->second, was);
    if (!write_place(fl, at->second, p))
        return false;
    if (!read)
        return true;
    auto in = [&](const std::unordered_map<uint32_t, uintptr_t> &map) {
        return [&](uint32_t k, Place &out) {
            auto it = map.find(k);
            return it != map.end() && read_place(r, it->second, out);
        };
    };
    for (const auto &[k, place] :
         linked_places(fl.links, element_key(kProfiles[profile].layout, comp), was, p, in(v.live), in(v.defs)))
        write_place(fl, v.live.at(k), place);
    return true;
}

// Writes the places a profile composes to wherever they differ from the live map; true when one was written.
bool recompose(Flow &fl, View &v, int p)
{
    Places want = compose(v.base_places[size_t(p)], fl.lib, p, true);
    bool wrote = false;
    for (const auto &[comp, place] : want) {
        auto &live = v.live_places[size_t(p)][comp];
        if (same(live, place))
            continue;
        if (place_element(fl, v, p, comp, clamped(place))) {
            live = clamped(place);
            wrote = true;
        }
    }
    return wrote;
}

std::string profile_label(int p) { return p >= 0 && p < PROFILES ? kProfiles[p].label : "?"; }

bool run(Flow &fl, View &v, const Cmd &c, int profile, uintptr_t ctrl, bool &wrote, std::array<bool, PROFILES> &dirty_profiles)
{
    Profile *pr = profile >= 0 ? &fl.lib.profiles[size_t(profile)] : nullptr;
    switch (c.op) {
    case Op::place:
    case Op::show_at: {
        if (profile < 0)
            return false;
        auto it = v.at[size_t(profile)].find(c.comp);
        if (it == v.at[size_t(profile)].end())
            return false;
        Place p = v.live_places[size_t(profile)][c.comp];
        if (c.op == Op::show_at) {
            p.enabled = true;
            fl.pending.push_back({c.comp, c.x, c.y, GetTickCount64() + PLACE_WAIT_MS});
            if (set_hidden(fl.lib, profile, c.comp, false))
                changed(fl);
        } else {
            apply(p, c.patch);
        }
        p = clamped(p);
        if (!place_element(fl, v, profile, c.comp, p))
            return false;
        v.live_places[size_t(profile)][c.comp] = p;
        wrote = true;
        return true;
    }
    case Op::profile: {
        void *vm = fl.vm.load(std::memory_order_acquire);
        int idx = c.a >= 0 && c.a < PROFILES ? fl.model.layout_of[size_t(c.a)] : -1;
        if (!vm || idx < 0 || !fl.select) {
            tell(fl,
                 "Can't switch to " + profile_label(c.a) + (vm ? ": the game has no such layout" : ": the editor is not ready"));
            return false;
        }
        uintptr_t data = sl::flow_data();
        if (!data || sl::Reader<Mem>{Mem{}}.ptr(reinterpret_cast<uintptr_t>(vm) + VM_DATA) != data) {
            tell(fl, "Can't switch to " + profile_label(c.a) + ": the editor's view model is stale");
            return false;
        }
        fl.select(vm, idx);
        swofty::log("[osd-editor] profile %s (layout %d) selected", kProfiles[c.a].layout, idx);
        return true;
    }
    case Op::toggle_layer:
        if (!pr || c.a < 0 || size_t(c.a) >= pr->layers.size())
            return false;
        pr->layers[size_t(c.a)].on = !pr->layers[size_t(c.a)].on;
        dirty_profiles[size_t(profile)] = true;
        return true;
    case Op::move_layer:
        if (!move_layer(fl.lib, profile, size_t(c.a), c.b))
            return false;
        dirty_profiles[size_t(profile)] = true;
        return true;
    case Op::remove_layer:
        if (!remove_layer(fl.lib, profile, size_t(c.a)))
            return false;
        dirty_profiles[size_t(profile)] = true;
        return true;
    case Op::add_layer:
        if (!add_layer(fl.lib, profile, c.text))
            return false;
        dirty_profiles[size_t(profile)] = true;
        return true;
    case Op::delete_preset: {
        const Preset *p = find(fl.lib, c.text);
        if (!p)
            return false;
        std::string name = p->name;
        for (int i = 0; i < PROFILES; i++) {
            auto &ls = fl.lib.profiles[size_t(i)].layers;
            for (size_t k = ls.size(); k-- > 0;)
                if (ls[k].preset == c.text) {
                    remove_layer(fl.lib, i, k);
                    dirty_profiles[size_t(i)] = true;
                }
        }
        fl.lib.presets.erase(
            std::remove_if(fl.lib.presets.begin(), fl.lib.presets.end(), [&](const Preset &x) { return x.id == c.text; }),
            fl.lib.presets.end());
        tell(fl, "Deleted preset \"" + name + "\"");
        return true;
    }
    case Op::save_edits: {
        std::string id = save_edits(fl.lib, profile, c.text);
        if (id.empty())
            return false;
        tell(fl, "Saved your edits as \"" + find(fl.lib, id)->name + "\" on top of " + profile_label(profile));
        return true;
    }
    case Op::clear_edits:
        if (!pr || pr->edits.empty())
            return false;
        pr->edits.clear();
        dirty_profiles[size_t(profile)] = true;
        tell(fl, "Cleared the unsaved edits of " + profile_label(profile));
        return true;
    case Op::rename: {
        Preset *p = find(fl.lib, c.comp);
        if (!p || c.text.empty())
            return false;
        if (p->name != c.text)
            p->name = unique_name(fl.lib, c.text);
        return true;
    }
    case Op::copy_from:
        if (profile < 0 || c.a < 0 || c.a >= PROFILES || c.a == profile)
            return false;
        copy_profile(fl.lib, c.a, profile, compose(v.base_places[size_t(c.a)], fl.lib, c.a, true),
                     v.base_places[size_t(profile)]);
        dirty_profiles[size_t(profile)] = true;
        tell(fl, "Copied " + profile_label(c.a) + " to " + profile_label(profile));
        return true;
    case Op::hide:
        if (!set_hidden(fl.lib, profile, c.comp, c.a != 0))
            return false;
        swofty::log("[osd-editor] %s %s on the %s tab", c.a ? "hid" : "showed", c.comp.c_str(), profile_label(profile).c_str());
        return true;
    case Op::step:
    case Op::undo:
    case Op::redo:
        return false;
    }
    (void)ctrl;
    return false;
}

int32_t layout_index(const sl::Reader<Mem> &r, uintptr_t data, const std::string &name)
{
    uintptr_t list = r.ptr(data + sl::LAYOUT_LIST), end = r.ptr(data + sl::LAYOUT_LIST_END);
    if (name.empty() || !list || end <= list || (end - list) / 8 > 32)
        return -1;
    for (size_t i = 0; i < (end - list) / 8; i++) {
        uintptr_t rec = r.ptr(list + i * 8);
        uintptr_t name_at = rec ? r.ptr(rec + L_NAME) : 0;
        if (name_at && nestr(r, r.ptr(name_at)) == name)
            return int32_t(i);
    }
    return -1;
}

bool live_ok(const sl::Reader<Mem> &r, const LiveHud &h, uintptr_t data, std::string &why)
{
    if (!runtime::session_life::session_live(runtime::session_kind()) || runtime::session_serial() != h.serial) {
        why = "the HUD screen belongs to another session";
        return false;
    }
    if (r.ptr(h.dynamic) != h.dynamic_vt || r.ptr(h.screen()) != h.screen_vt) {
        why = "the HUD screen is gone";
        return false;
    }
    if (r.ptr(h.screen() + LIVE_DATA) != data) {
        why = "the HUD screen reads other customisation data";
        return false;
    }
    return true;
}

bool build_live(Flow &fl, const sl::Reader<Mem> &r, const LiveHud &h, const LivePath &want, int32_t index)
{
    namespace g = swofty::game;
    if (!fl.dynamic || !g::Ne_Make_StrFromCStr.address() || want.parts.empty() || want.parts.size() > PATH_MAX_PARTS)
        return false;
    GamePath p;
    g::Ne_Make_StrFromCStr(&p.root, want.root.c_str(), 0, 0);
    for (const std::string &part : want.parts)
        g::Ne_Make_StrFromCStr(&p.parts[p.count++], part.c_str(), 0, 0);
    uintptr_t node = r.ptr(h.screen() + LIVE_INDEX_NODE);
    uint8_t flags = 1;
    if (fl.set_int && node && r.get(node + NODE_FLAGS, flags) && !(flags & 1))
        fl.set_int(reinterpret_cast<void *>(node), &index, 0, 0);
    fl.dynamic.call<uint64_t>(reinterpret_cast<void *>(h.dynamic), &p, reinterpret_cast<void *>(h.ctx), char(0));
    g::Ne_Make_StrFromCStr(&p.root, nullptr, 0, 0);
    for (uint64_t i = 0; i < p.count; i++)
        g::Ne_Make_StrFromCStr(&p.parts[i], nullptr, 0, 0);
    return true;
}

void steer_live(Flow &fl, const sl::Reader<Mem> &r, uintptr_t data, bool open, const std::string &editor_layout)
{
    if (fl.live_off)
        return;
    LiveHud h;
    LivePath want;
    {
        std::lock_guard<std::mutex> g(fl.live_lock);
        if (!steer(fl.live, open, editor_layout, want))
            return;
        h = fl.live;
    }
    std::string why;
    if (!live_ok(r, h, data, why)) {
        if (why != fl.live_why)
            swofty::log("[osd-editor] the HUD art stays on %s: %s", h.shown.text().c_str(), why.c_str());
        fl.live_why = why;
        if (!open) {
            std::lock_guard<std::mutex> g(fl.live_lock);
            if (fl.live.dynamic == h.dynamic)
                fl.live = LiveHud{};
        }
        return;
    }
    int32_t index = layout_index(r, data, want.layout());
    if (!build_live(fl, r, h, want, index)) {
        why = "the game's string or layout function is missing";
        if (why != fl.live_why)
            swofty::log("[osd-editor] the HUD art stays on %s: %s", h.shown.text().c_str(), why.c_str());
        fl.live_why = why;
        return;
    }
    {
        std::lock_guard<std::mutex> g(fl.live_lock);
        if (fl.live.dynamic == h.dynamic)
            fl.live.shown = want;
    }
    fl.start = StartWatch{};
    if (want == h.session) {
        fl.start.on = true;
        fl.start.dynamic = h.dynamic;
    }
    fl.live_why.clear();
    swofty::log("[osd-editor] the HUD screen now shows %s (layout %d)%s", want.text().c_str(), index,
                open ? " for the editor's tab" : ", the session's own");
    fl.reapply_at = open ? GetTickCount64() + REAPPLY_MS : 0;
}

bool update_masks(Flow &fl)
{
    HiddenKeys want = fl.leave.load(std::memory_order_acquire) ? HiddenKeys{} : hidden_keys(fl.lib, fl.elems, fl.links);
    std::lock_guard<std::mutex> g(fl.mask_lock);
    bool was = fl.masking;
    fl.masking = !want.empty();
    if (want == fl.masked && was == fl.masking)
        return false;
    bool art = !(want.stock == fl.masked.stock);
    fl.masked = std::move(want);
    return art;
}

void start_children(Flow &fl, const sl::Reader<Mem> &r, uintptr_t data)
{
    StartWatch &st = fl.start;
    ULONGLONG now = GetTickCount64();
    if (!st.on || now < st.next)
        return;
    st.next = now + START_POLL_MS;
    LiveHud h;
    {
        std::lock_guard<std::mutex> g(fl.live_lock);
        h = fl.live;
    }
    std::string why;
    if (h.dynamic != st.dynamic || !(h.shown == h.session))
        why = "the HUD screen shows another layout";
    std::vector<Child> kids;
    if (why.empty() && live_ok(r, h, data, why) && !read_children(r, h.dynamic, kids))
        why = "its element list is not readable";
    if (!why.empty()) {
        st.on = false;
        swofty::log("[osd-editor] stopped starting the rebuilt HUD elements (%zu started): %s", st.started, why.c_str());
        return;
    }
    uint8_t screen_flags = 0;
    r.get(h.screen() + VM_FLAGS, screen_flags);
    uintptr_t mgr = r.ptr(h.dynamic + DYN_MGR);
    Starts plan = plan_starts(kids, screen_flags, mgr && r.ptr(mgr + MGR_LIVE));
    for (uint32_t id : plan.ids) {
        BindingMsg msg;
        msg.vtable = fl.msg_vt;
        msg.id = id;
        msg.id2 = id;
        fl.dispatch(reinterpret_cast<void *>(mgr), &msg);
        st.started++;
    }
    if ((screen_flags & VM_ACTIVE) && !st.active_since)
        st.active_since = now;
    bool window_over = st.active_since && now - st.active_since >= START_WINDOW_MS;
    if (plan.ids.empty() && (plan.settled() || window_over)) {
        st.on = false;
        swofty::log("[osd-editor] the rebuilt HUD has %zu elements: %zu started by the editor, %zu running, %zu idle, %zu not "
                    "bound",
                    plan.children, st.started, plan.running, plan.idle, plan.unbound);
    }
}

void frame(double, void *)
{
    InFrame scope;
    Flow &fl = flow();
    uintptr_t data = sl::flow_data();
    if (!data)
        return;
    Mem m;
    sl::Reader<Mem> r{m};
    uintptr_t ctrl = r.editor(data);
    bool open = ctrl != 0;
    start_children(fl, r, data);
    if (!open) {
        unmask(fl, data, "the editor closed");
        steer_live(fl, r, data, false, {});
        if (fl.was_open) {
            fl.was_open = false;
            fl.open.store(false, std::memory_order_release);
            uint32_t how = fl.leave.exchange(0);
            if (how == CMD_DISCARD) {
                discard(fl.lib, fl.at_open);
                fl.lib_serial++;
                swofty::log("[osd-editor] the HUD editor closed discarding its changes; the preset layers are back as they were");
            } else {
                View v;
                read_view(fl, r, data, v);
                for (int p = 0; p < PROFILES; p++)
                    reconcile(fl.lib, p, v.base_places[size_t(p)], v.live_places[size_t(p)]);
                swofty::log("[osd-editor] the HUD editor closed%s", how == CMD_SAVE ? " saving its changes" : "");
                const std::map<std::string, sl::Default> reads = sl::read_defaults();
                const std::string what = close_summary(fl.opened, v.live_places, slot_entries(r, v, reads), reads);
                if (!what.empty())
                    swofty::log("[osd-editor] as it closed: %s", what.c_str());
            }
            fl.base = {};
            fl.saved = {};
            save(fl);
            fl.history.clear();
            std::lock_guard<std::mutex> g(fl.lock);
            fl.model.open = false;
            fl.cmds.clear();
        } else if (fl.dirty && GetTickCount64() >= fl.save_after) {
            save(fl);
        }
        return;
    }
    fl.ctrl_vt.store(r.ptr(ctrl), std::memory_order_release);
    refresh_elements(fl, r, data);
    refresh_links(fl, r, data);
    int32_t layout = -1;
    r.get(ctrl + sl::C_LAYOUT, layout);
    std::array<int, PROFILES> layout_of{-1, -1, -1, -1, -1};
    int profile = -1;
    std::string editor_layout;
    uintptr_t list = r.ptr(data + sl::LAYOUT_LIST), end = r.ptr(data + sl::LAYOUT_LIST_END);
    if (list && end > list && (end - list) / 8 <= 32)
        for (size_t i = 0; i < (end - list) / 8; i++) {
            uintptr_t rec = r.ptr(list + i * 8);
            if (!rec)
                continue;
            uintptr_t name_at = r.ptr(rec + L_NAME);
            std::string name = name_at ? nestr(r, r.ptr(name_at)) : std::string();
            if (int(i) == layout)
                editor_layout = name;
            if (profile_of(name) < 0)
                name = after_prefix(nestr(r, r.ptr(rec + L_LABEL)), LAYOUT_LABEL);
            int p = profile_of(name);
            if (p < 0)
                continue;
            layout_of[size_t(p)] = int(i);
            if (int(i) == layout)
                profile = p;
        }
    steer_live(fl, r, data, true, editor_layout);
    if (fl.reapply_at && GetTickCount64() >= fl.reapply_at) {
        fl.reapply_at = 0;
        if (fl.apply)
            fl.apply(reinterpret_cast<void *>(ctrl), APPLY_ALL);
    }
    View v;
    read_view(fl, r, data, v);
    if (!fl.was_open) {
        fl.was_open = true;
        fl.leave.store(0);
        load(fl);
        size_t edits = 0, saved = 0;
        for (int p = 0; p < PROFILES; p++) {
            size_t i = size_t(p);
            fl.base[i] = base_of(v.def_places[i], fl.lib, p, v.live_places[i]);
            v.base_places[i] = fl.base[i];
            fl.saved[i] = moved_from(fl.base[i], v.def_places[i]);
            reconcile(fl.lib, p, v.base_places[i], v.live_places[i]);
            edits += fl.lib.profiles[i].edits.size();
            saved += fl.saved[i];
        }
        fl.at_open = fl.lib;
        fl.opened = {};
        fl.lib_serial++;
        fl.placed = fl.changed = fl.told_placed = fl.placed_why_logged = false;
        uint8_t custom = 0;
        fl.custom_at_open.store(r.get(data + DATA_CUSTOM, custom) ? int(custom) : -1, std::memory_order_release);
        fl.pending.clear();
        fl.history.clear();
        size_t defaults = v.defs.size(), live = v.live.size();
        swofty::log("[osd-editor] the HUD editor opened on layout %d (%s): %zu live and %zu default placements, %zu saved away "
                    "from the default under the layers, %zu unsaved edit(s), view model %s",
                    layout, profile >= 0 ? kProfiles[profile].layout : "?", live, defaults, saved, edits,
                    fl.vm.load() ? "known" : "not seen yet");
    }
    for (int p = 0; p < PROFILES; p++)
        fl.opened[size_t(p)].insert(v.live_places[size_t(p)].begin(), v.live_places[size_t(p)].end());
    std::vector<Cmd> cmds;
    {
        std::lock_guard<std::mutex> g(fl.lock);
        cmds.swap(fl.cmds);
        fl.model.layout_of = layout_of;
    }
    bool wrote = false;
    std::array<bool, PROFILES> dirty_profiles{};
    bool lib_changed = false;
    Patches edits_before = profile >= 0 ? fl.lib.profiles[size_t(profile)].edits : Patches{};
    auto flush = [&] {
        for (int p = 0; p < PROFILES; p++)
            if (dirty_profiles[size_t(p)]) {
                dirty_profiles[size_t(p)] = false;
                if (recompose(fl, v, p) && p == profile)
                    wrote = true;
            }
    };
    auto settle = [&] {
        if (profile >= 0)
            reconcile(fl.lib, profile, v.base_places[size_t(profile)], v.live_places[size_t(profile)]);
    };
    for (const Cmd &c : cmds) {
        if (profile < 0 && (c.op == Op::step || c.op == Op::undo || c.op == Op::redo))
            continue;
        if (c.op == Op::step) {
            settle();
            if (c.a)
                fl.history.begin(fl.lib, profile);
            else
                fl.history.end_all(fl.lib);
            continue;
        }
        if (c.op == Op::undo || c.op == Op::redo) {
            settle();
            if (c.op == Op::undo ? fl.history.undo(fl.lib, profile) : fl.history.redo(fl.lib, profile)) {
                dirty_profiles[size_t(profile)] = true;
                lib_changed = true;
                fl.pending.clear();
                flush();
            }
            continue;
        }
        bool tracked = profile >= 0 && c.op != Op::profile && !fl.history.in_gesture(profile);
        Snapshot before;
        if (tracked) {
            settle();
            before = snapshot_of(fl.lib, profile);
        }
        bool library = c.op != Op::place && c.op != Op::show_at && c.op != Op::profile;
        if (run(fl, v, c, profile, ctrl, wrote, dirty_profiles) && library)
            lib_changed = true;
        flush();
        if (tracked) {
            settle();
            fl.history.change(profile, std::move(before), snapshot_of(fl.lib, profile));
        }
    }
    if (profile >= 0) {
        ULONGLONG now = GetTickCount64();
        for (size_t i = 0; i < fl.pending.size();) {
            Pending &pd = fl.pending[i];
            sl::Box b = r.box(ctrl, element_key(kProfiles[profile].layout, pd.comp));
            auto it = v.at[size_t(profile)].find(pd.comp);
            if (b.valid && it != v.at[size_t(profile)].end()) {
                Place p = v.live_places[size_t(profile)][pd.comp];
                p.x += pd.ux - (b.x0 + b.x1) * 0.5f;
                p.y += pd.uy - (b.y0 + b.y1) * 0.5f;
                if (place_element(fl, v, profile, pd.comp, p)) {
                    v.live_places[size_t(profile)][pd.comp] = p;
                    wrote = true;
                }
                fl.pending.erase(fl.pending.begin() + long(i));
                continue;
            }
            if (now >= pd.until) {
                fl.pending.erase(fl.pending.begin() + long(i));
                continue;
            }
            i++;
        }
    }
    if (update_masks(fl) && fl.apply)
        wrote = true;
    if (fl.game_applied.exchange(false, std::memory_order_acq_rel) && fl.apply) {
        std::lock_guard<std::mutex> g(fl.mask_lock);
        wrote = wrote || (fl.masking && !fl.masked.stock.empty());
    }
    if (wrote && fl.apply)
        fl.apply(reinterpret_cast<void *>(ctrl), APPLY_ALL);
    bool again = fl.activated_again.exchange(false, std::memory_order_acq_rel);
    if (again && fl.changed)
        fl.told_placed = false;
    if (fl.placed || (again && fl.changed)) {
        fl.changed = fl.changed || fl.placed;
        tell_placed(fl, data, fl.placed);
        fl.placed = false;
    }
    if (profile >= 0) {
        settle();
        if (!same(edits_before, fl.lib.profiles[size_t(profile)].edits))
            fl.lib_serial++;
    }
    if (lib_changed)
        changed(fl);
    if (fl.dirty && GetTickCount64() >= fl.save_after)
        save(fl);

    Model next;
    next.open = true;
    next.profile = profile;
    next.layout = layout;
    next.layout_of = layout_of;
    next.undo = fl.history.undo_count(profile);
    next.redo = fl.history.redo_count(profile);
    next.saved = fl.saved;
    if (profile >= 0)
        for (const Elem &e : fl.elems) {
            if (e.profile != profile || !in_session(fl, e))
                continue;
            auto lp = v.live_places[size_t(profile)].find(e.comp);
            if (lp == v.live_places[size_t(profile)].end())
                continue;
            Item it;
            it.comp = e.comp;
            it.label = pretty(e.comp);
            if (auto src = fl.sources.find(e.comp); src != fl.sources.end()) {
                it.source = src->second;
                if (it.source.id != UNKNOWN_SOURCE)
                    it.label = pretty(sl::slot_of(e.comp, it.source.id));
            }
            it.key = e.key;
            it.place = lp->second;
            it.editable = r.layout_has(data, ctrl, e.key);
            it.hidden = is_hidden(fl.lib, profile, e.comp);
            sl::Box b = r.box(ctrl, e.key);
            if (b.valid) {
                it.has_box = true;
                it.box[0] = b.x0;
                it.box[1] = b.y0;
                it.box[2] = b.x1;
                it.box[3] = b.y1;
            }
            next.items.push_back(std::move(it));
        }
    std::sort(next.items.begin(), next.items.end(), [](const Item &a, const Item &b) { return a.label < b.label; });
    next.note = fl.note;
    next.note_at = fl.note_at;
    std::lock_guard<std::mutex> g(fl.lock);
    next.lib_serial = fl.lib_serial;
    if (fl.model.lib_serial != fl.lib_serial)
        next.lib = fl.lib;
    else
        next.lib = std::move(fl.model.lib);
    fl.model = std::move(next);
    fl.open.store(true, std::memory_order_release);
    if (!fl.told_open) {
        fl.told_open = true;
        swofty::log("[osd-editor] the HUD editor's mouse tools are drawing (%zu elements in %s)", fl.model.items.size(),
                    profile >= 0 ? kProfiles[profile].layout : "?");
    }
}

bool env_off(const char *name)
{
    char v[8] = {};
    DWORD n = GetEnvironmentVariableA(name, v, sizeof v);
    return n && n < sizeof v && v[0] == '0';
}

void hook_live(Flow &fl)
{
    fl.live_off = true;
    if (env_off("SWOFTY_OSD_LIVE")) {
        swofty::log("[osd-editor] the HUD art keeps the session's layout: SWOFTY_OSD_LIVE=0");
        return;
    }
    uintptr_t dynamic = swofty::api->resolve("Game_Read_MfdConfig");
    if (!dynamic)
        dynamic = runtime::find(S_DYNAMIC, "HUD editor", "osd-editor");
    uintptr_t set_int = swofty::api->resolve("Ne_Property_SetS32IfChanged");
    if (!set_int)
        set_int = runtime::find(S_SET_INT, "HUD editor", "osd-editor");
    if (!dynamic || !swofty::mem::in_image(dynamic) || !swofty::game::Ne_Make_StrFromCStr.address()) {
        swofty::log("[osd-editor] the HUD screen's layout function did not resolve; the HUD art keeps the session's layout and "
                    "only the boxes follow the tabs");
        return;
    }
    uintptr_t dispatch = runtime::find(runtime::S_DISPATCH, "HUD editor", "osd-editor");
    uintptr_t broadcast = runtime::find(S_BROADCAST, "HUD editor", "osd-editor");
    uintptr_t msg_vt = 0;
    if (broadcast && swofty::mem::in_image(broadcast) && swofty::mem::readable(broadcast + BROADCAST_LEA, 7)) {
        const auto *b = reinterpret_cast<const uint8_t *>(broadcast + BROADCAST_LEA);
        if (b[0] == 0x4c && b[1] == 0x8d && b[2] == 0x3d)
            msg_vt = broadcast + BROADCAST_LEA_END + *reinterpret_cast<const int32_t *>(b + 3);
    }
    if (!dispatch || !swofty::mem::in_image(dispatch) || !msg_vt || !swofty::mem::in_image(msg_vt)) {
        swofty::log("[osd-editor] the game's view model start message did not resolve (dispatcher %s, message %s); the HUD art "
                    "keeps the session's layout and only the boxes follow the tabs",
                    dispatch ? "ok" : "missing", msg_vt ? "ok" : "missing");
        return;
    }
    auto h = safetyhook::InlineHook::create(reinterpret_cast<void *>(dynamic), reinterpret_cast<void *>(&dynamic_hook));
    if (!h) {
        swofty::log("[osd-editor] hooking the HUD screen's layout function failed; the HUD art keeps the session's layout");
        return;
    }
    fl.dynamic = std::move(*h);
    if (set_int && swofty::mem::in_image(set_int))
        fl.set_int = reinterpret_cast<SetInt_t>(set_int);
    fl.dispatch = reinterpret_cast<Dispatch_t>(dispatch);
    fl.msg_vt = msg_vt;
    fl.live_off = false;
    uintptr_t base = swofty::api->module_base();
    swofty::log("[osd-editor] the HUD art follows the tabs: layouts base+0x%llx, layout index setter base+0x%llx, start "
                "message base+0x%llx through base+0x%llx",
                (unsigned long long)(dynamic - base), (unsigned long long)(fl.set_int ? set_int - base : 0),
                (unsigned long long)(msg_vt - base), (unsigned long long)(dispatch - base));
}

}

bool wants_overlay() { return flow().hooked; }

bool drawing() { return flow().open.load(std::memory_order_acquire); }

bool slot_hidden(uint32_t element_key)
{
    Flow &fl = flow();
    std::lock_guard<std::mutex> g(fl.mask_lock);
    return fl.masking && std::binary_search(fl.masked.slots.begin(), fl.masked.slots.end(), element_key);
}

void push(const Cmd &c)
{
    Flow &fl = flow();
    std::lock_guard<std::mutex> g(fl.lock);
    if (!fl.model.open)
        return;
    if (c.op == Op::place && !fl.cmds.empty() && fl.cmds.back().op == Op::place && fl.cmds.back().comp == c.comp)
        merge(fl.cmds.back().patch, c.patch);
    else if (fl.cmds.size() < 256)
        fl.cmds.push_back(c);
}

Model snapshot(uint64_t known_serial, bool &lib_changed)
{
    Flow &fl = flow();
    std::lock_guard<std::mutex> g(fl.lock);
    Model m;
    m.open = fl.model.open;
    m.profile = fl.model.profile;
    m.layout = fl.model.layout;
    m.layout_of = fl.model.layout_of;
    m.items = fl.model.items;
    m.note = fl.model.note;
    m.note_at = fl.model.note_at;
    m.lib_serial = fl.model.lib_serial;
    m.undo = fl.model.undo;
    m.redo = fl.model.redo;
    m.saved = fl.model.saved;
    lib_changed = known_serial != fl.model.lib_serial;
    if (lib_changed)
        m.lib = fl.model.lib;
    return m;
}

Toggle player_toggle()
{
    SwoftySettingValue v{};
    if (!::settings_get(PLAYER_OPTION, SWOFTY_SETTING_TOGGLE, &v))
        return Toggle::unset;
    return v.toggle ? Toggle::on : Toggle::off;
}

void setup()
{
    Flow &fl = flow();
    Gate gate = editor_gate(env_off("SWOFTY_OSD_EDITOR"), player_toggle());
    if (!gate.on) {
        swofty::log("[osd-editor] %s", gate.why);
        return;
    }
    if (!runtime::verified_build()) {
        swofty::log("[osd-editor] this build is not one whose HUD editor is proven; the editor keeps only the game's controls");
        return;
    }
    uintptr_t activated = runtime::find(S_ACTIVATED, "HUD editor", "osd-editor");
    uintptr_t command = runtime::find(S_COMMAND, "HUD editor", "osd-editor");
    uintptr_t select = runtime::find(S_SELECT, "HUD editor", "osd-editor");
    uintptr_t apply = swofty::api->resolve("Game_HudCustomisation_ApplyData");
    if (!apply)
        apply = runtime::find(S_APPLY, "HUD editor", "osd-editor");
    if (!activated || !command || !select || !apply || !swofty::mem::in_image(activated) || !swofty::mem::in_image(command) ||
        !swofty::mem::in_image(select) || !swofty::mem::in_image(apply)) {
        swofty::log("[osd-editor] the HUD editor's functions did not resolve (screen %s, commands %s, layout %s, apply %s); the "
                    "editor keeps only the game's controls",
                    activated ? "ok" : "missing", command ? "ok" : "missing", select ? "ok" : "missing",
                    apply ? "ok" : "missing");
        return;
    }
    auto a = safetyhook::InlineHook::create(reinterpret_cast<void *>(activated), reinterpret_cast<void *>(&activated_hook));
    auto c = safetyhook::InlineHook::create(reinterpret_cast<void *>(command), reinterpret_cast<void *>(&command_hook));
    if (!a || !c) {
        swofty::log("[osd-editor] hooking the HUD editor's view model failed; the editor keeps only the game's controls");
        return;
    }
    fl.activated = std::move(*a);
    fl.command = std::move(*c);
    fl.select = reinterpret_cast<Select_t>(select);
    fl.apply = reinterpret_cast<Apply_t>(apply);
    auto ap = safetyhook::InlineHook::create(reinterpret_cast<void *>(apply), reinterpret_cast<void *>(&apply_hook));
    if (ap)
        fl.apply_inline = std::move(*ap);
    else
        swofty::log("[osd-editor] hooking the HUD customisation's apply failed; a hidden stock element keeps its art on the "
                    "editor's canvas");
    fl.hooked = true;
    hook_live(fl);
    uintptr_t base = swofty::api->module_base();
    swofty::log("[osd-editor] HUD editor hooked: screen base+0x%llx, commands base+0x%llx, layout base+0x%llx, apply base+0x%llx",
                (unsigned long long)(activated - base), (unsigned long long)(command - base), (unsigned long long)(select - base),
                (unsigned long long)(apply - base));
}

void start()
{
    Flow &fl = flow();
    if (!fl.hooked || fl.ticking)
        return;
    const SwoftyEvents *ev = runtime::events_table();
    uint32_t token = 0;
    if (!ev || !ev->on_frame) {
        swofty::log("[osd-editor] no flow tick; the editor keeps only the game's controls");
        return;
    }
    runtime::frame_probe_name("osd_editor");
    ev->on_frame(frame, nullptr, &token);
    fl.ticking = true;
}

std::string state_json()
{
    Flow &fl = flow();
    std::lock_guard<std::mutex> g(fl.lock);
    const Model &m = fl.model;
    std::string o = "{\"open\":" + std::string(m.open ? "true" : "false");
    o += ",\"hooked\":" + std::string(fl.hooked ? "true" : "false");
    o += ",\"vm\":" + std::string(fl.vm.load() ? "true" : "false");
    o += ",\"profile\":" + json_str(m.profile >= 0 ? kProfiles[m.profile].layout : "");
    o += ",\"undo\":" + std::to_string(m.undo) + ",\"redo\":" + std::to_string(m.redo);
    size_t edits = m.profile >= 0 ? m.lib.profiles[size_t(m.profile)].edits.size() : 0;
    o += ",\"edits\":" + std::to_string(edits) + ",\"saved\":" + std::to_string(m.profile >= 0 ? m.saved[size_t(m.profile)] : 0);
    o += ",\"layout\":" + std::to_string(m.layout);
    o += ",\"layouts\":{";
    for (int i = 0; i < PROFILES; i++)
        o += std::string(i ? "," : "") + json_str(kProfiles[i].layout) + ":" + std::to_string(m.layout_of[size_t(i)]);
    o += "},\"file\":" + json_str(runtime::narrow(fl.file));
    size_t placed = 0, boxes = 0;
    std::string items;
    for (const Item &it : m.items) {
        placed += it.place.enabled;
        boxes += it.has_box;
        items += std::string(items.empty() ? "" : ",") + "{\"comp\":" + json_str(it.comp) + ",\"x\":" + json_num(it.place.x) +
                 ",\"y\":" + json_num(it.place.y) + ",\"enabled\":" + (it.place.enabled ? "true" : "false") +
                 ",\"opacity\":" + json_num(it.place.opacity) + ",\"scale\":" + json_num(it.place.scale) +
                 ",\"editable\":" + (it.editable ? "true" : "false") + ",\"hidden\":" + (it.hidden ? "true" : "false");
        if (it.has_box)
            items += ",\"box\":[" + json_num(it.box[0]) + "," + json_num(it.box[1]) + "," + json_num(it.box[2]) + "," +
                     json_num(it.box[3]) + "]";
        items += "}";
    }
    o += ",\"count\":" + std::to_string(m.items.size()) + ",\"placed\":" + std::to_string(placed) +
         ",\"boxes\":" + std::to_string(boxes);
    o += ",\"items\":[" + items + "]";
    o += ",\"library\":" + to_json(m.lib);
    o += ",\"note\":" + json_str(m.note);
    return o + "}";
}

bool test_read(const std::string &path, std::string &out, std::string &why)
{
    if (path == "osd.state") {
        out = state_json();
        return true;
    }
    if (path == "osd.ui") {
        out = ui_state_json();
        return true;
    }
    if (path.rfind("osd.target.", 0) == 0) {
        float x = 0, y = 0;
        if (!ui_target(path.substr(11), x, y)) {
            why = "the editor draws no " + path.substr(11);
            return false;
        }
        out = "{\"x\":" + json_num(x) + ",\"y\":" + json_num(y) + "}";
        return true;
    }
    why = "no reader for " + path + " (osd.state, osd.ui, osd.target.<name>)";
    return false;
}

}

namespace runtime {

void osd_editor_setup() { hud::osd::setup(); }

void osd_editor_start() { hud::osd::start(); }

}
