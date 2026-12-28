#pragma once

#include <cstdint>
#include <cstring>
#include <string>
#include <unordered_map>
#include <vector>

// The game's HUD customisation data (the object the game loads hud_customisation.xml into, applies to the HUD,
// edits in the HUD editor and saves) and what a hud.slot reads from it. Every read goes through Mem, so the host
// tests walk a fake heap and the core checks each address before it reads.
namespace hud::slots {

inline constexpr const char *kLayouts[] = {"race", "qualifying", "practice", "time_trial", "elimination"};

inline constexpr uintptr_t DATA_AT_OWNER = 0x838;
inline constexpr uintptr_t MAP = 0x640;
inline constexpr uintptr_t MAP_ENTRIES = 0x18, MAP_INFO = 0x20;
inline constexpr uintptr_t ENTRY = 0x24;
inline constexpr uintptr_t E_X = 0x8, E_Y = 0xc, E_ENABLED = 0x10, E_OPACITY = 0x14, E_SCALE = 0x18;
inline constexpr uintptr_t LISTENERS = 0x6c8, LISTENERS_END = 0x6d0, LISTENER = 0x10;
inline constexpr uintptr_t LAYOUT_LIST = 0x2e0, LAYOUT_LIST_END = 0x2e8;
inline constexpr uintptr_t C_EDITOR = 0x8a, C_LAYOUT = 0x94;
inline constexpr uintptr_t C_BOXES = 0x130, C_BOXES_INFO = 0x138;
inline constexpr uintptr_t L_COUNT = 0x10, L_KEYS = 0x18, L_FILTERS = 0x28, L_FILTERS_END = 0x30, FILTER = 0x28;
inline constexpr uintptr_t F_KEYS = 0x10, F_KEYS_END = 0x18;
inline constexpr uintptr_t B_MIN = 0x10, B_MAX = 0x20, B_VALID = 0x34;
inline constexpr uintptr_t LINKED = 0x6e0, LINKED_ENTRY = 0x28, LINKED_KEYS = 0x10, LINKED_KEYS_END = 0x18;
inline constexpr size_t MAX_ENTRIES = 1 << 16, MAX_LINKED = 64;

inline uint32_t djb2(const std::string &s)
{
    uint32_t h = 5381;
    for (unsigned char c : s)
        h = h * 33 + c;
    return h;
}

inline std::string clean(const std::string &s)
{
    std::string out;
    for (char c : s) {
        char l = (c >= 'A' && c <= 'Z') ? char(c - 'A' + 'a') : c;
        out += ((l >= 'a' && l <= 'z') || (l >= '0' && l <= '9')) ? l : '_';
    }
    return out;
}

inline std::string key(const std::string &addon, const std::string &slot) { return "swofty_" + clean(addon) + "_" + clean(slot); }

// The index in `addons` of the one whose slot has this key: the longest id that fits, since a key joins the id and the slot
// with the character that also replaces an id's dots. -1 when none fits.
template <class Addon> int owner_of(const std::string &slot_key, const std::vector<Addon> &addons)
{
    int best = -1;
    size_t len = 0;
    for (size_t i = 0; i < addons.size(); i++) {
        std::string prefix = key(addons[i].id, "");
        if (!addons[i].id.empty() && prefix.size() > len && slot_key.size() > prefix.size() &&
            slot_key.compare(0, prefix.size(), prefix) == 0) {
            best = int(i);
            len = prefix.size();
        }
    }
    return best;
}

// The slot's own part of a key of `addon`'s.
inline std::string slot_of(const std::string &slot_key, const std::string &addon)
{
    return slot_key.substr(key(addon, "").size());
}

struct Entry {
    bool found = false;
    float x = 0, y = 0, opacity = 1, scale = 1;
    bool enabled = true;
};

struct Box {
    bool valid = false;
    float x0 = 0, y0 = 0, x1 = 0, y1 = 0;
};

template <class Mem> struct Reader {
    const Mem &m;

    template <class T> bool get(uintptr_t a, T &out) const
    {
        if (!a || !m.readable(a, sizeof(T)))
            return false;
        std::memcpy(&out, reinterpret_cast<const void *>(m.translate(a)), sizeof(T));
        return true;
    }

    uintptr_t ptr(uintptr_t a) const
    {
        uintptr_t v = 0;
        return get(a, v) ? v : 0;
    }

    Entry entry(uintptr_t data, uint32_t key) const
    {
        Entry e;
        uintptr_t entries = ptr(data + MAP + MAP_ENTRIES), info = ptr(data + MAP + MAP_INFO);
        if (!entries || info <= entries || (info - entries) % ENTRY)
            return e;
        size_t n = (info - entries) / ENTRY;
        if (n > MAX_ENTRIES)
            return e;
        for (size_t i = 0; i < n; i++) {
            uint8_t used = 0;
            uint32_t k = 0;
            uintptr_t at = entries + i * ENTRY;
            if (!get(info + i, used) || !used || !get(at, k) || k != key)
                continue;
            uint8_t on = 1;
            if (!get(at + E_X, e.x) || !get(at + E_Y, e.y) || !get(at + E_ENABLED, on) || !get(at + E_OPACITY, e.opacity) ||
                !get(at + E_SCALE, e.scale))
                return Entry{};
            e.enabled = on != 0;
            e.found = true;
            return e;
        }
        return e;
    }

    // The elements the game places together (dynamicGroup in hud_layouts): the group element's key, then the keys of
    // the elements that go where it goes. Each has a map entry of its own.
    std::unordered_map<uint32_t, std::vector<uint32_t>> linked(uintptr_t data) const
    {
        std::unordered_map<uint32_t, std::vector<uint32_t>> out;
        uintptr_t entries = ptr(data + LINKED + MAP_ENTRIES), info = ptr(data + LINKED + MAP_INFO);
        if (!entries || info <= entries || (info - entries) % LINKED_ENTRY || (info - entries) / LINKED_ENTRY > MAX_ENTRIES)
            return out;
        size_t n = (info - entries) / LINKED_ENTRY;
        for (size_t i = 0; i < n; i++) {
            uint8_t used = 0;
            uint32_t k = 0;
            uintptr_t at = entries + i * LINKED_ENTRY;
            if (!get(info + i, used) || !used || !get(at, k))
                continue;
            uintptr_t b = ptr(at + LINKED_KEYS), e = ptr(at + LINKED_KEYS_END);
            if (!b || e <= b || (e - b) % 4 || (e - b) / 4 > MAX_LINKED)
                continue;
            for (uintptr_t p = b; p < e; p += 4) {
                uint32_t f = 0;
                if (get(p, f) && f != k)
                    out[k].push_back(f);
            }
        }
        return out;
    }

    uintptr_t editor(uintptr_t data) const
    {
        uintptr_t b = ptr(data + LISTENERS), end = ptr(data + LISTENERS_END);
        if (!b || end <= b || (end - b) / LISTENER > 64)
            return 0;
        for (uintptr_t at = b; at < end; at += LISTENER) {
            uintptr_t ctrl = ptr(at + 8);
            uint8_t mode = 0;
            if (ctrl && get(ctrl + C_EDITOR, mode) && mode)
                return ctrl;
        }
        return 0;
    }

    uintptr_t any_controller(uintptr_t data) const
    {
        uintptr_t b = ptr(data + LISTENERS), end = ptr(data + LISTENERS_END);
        if (!b || end <= b || (end - b) / LISTENER > 64)
            return 0;
        uintptr_t editor_ctrl = editor(data);
        if (editor_ctrl)
            return editor_ctrl;
        return ptr(b + 8);
    }

    bool in_list(uintptr_t keys, size_t n, uint32_t key) const
    {
        if (n > MAX_ENTRIES)
            return false;
        for (size_t i = 0; i < n; i++) {
            uint32_t k = 0;
            if (get(keys + i * 4, k) && k == key)
                return true;
        }
        return false;
    }

    uintptr_t layout_record(uintptr_t data, uintptr_t ctrl) const
    {
        int32_t index = -1;
        uintptr_t list = ptr(data + LAYOUT_LIST), end = ptr(data + LAYOUT_LIST_END);
        if (!ctrl || !get(ctrl + C_LAYOUT, index) || index < 0 || !list || end <= list || size_t(index) >= (end - list) / 8)
            return 0;
        return ptr(list + size_t(index) * 8);
    }

    bool layout_has(uintptr_t data, uintptr_t ctrl, uint32_t key) const
    {
        uintptr_t l = layout_record(data, ctrl);
        if (!l)
            return false;
        uint32_t count = 0;
        if (get(l + L_COUNT, count) && in_list(ptr(l + L_KEYS), count, key))
            return true;
        uintptr_t f = ptr(l + L_FILTERS), fend = ptr(l + L_FILTERS_END);
        if (!f || fend <= f || (fend - f) / FILTER > 16)
            return false;
        for (uintptr_t at = f; at < fend; at += FILTER) {
            uintptr_t kb = ptr(at + F_KEYS), ke = ptr(at + F_KEYS_END);
            if (kb && ke > kb && in_list(kb, (ke - kb) / 4, key))
                return true;
        }
        return false;
    }

    Box box(uintptr_t ctrl, uint32_t key) const
    {
        Box b;
        uintptr_t entries = ptr(ctrl + C_BOXES), info = ptr(ctrl + C_BOXES_INFO);
        if (!entries || info <= entries || (info - entries) % 8 || (info - entries) / 8 > MAX_ENTRIES)
            return b;
        size_t n = (info - entries) / 8;
        for (size_t i = 0; i < n; i++) {
            uint8_t used = 0;
            if (!get(info + i, used) || !used)
                continue;
            uintptr_t rec = ptr(entries + i * 8);
            uint32_t k = 0;
            if (!rec || !get(rec, k) || k != key)
                continue;
            uint8_t valid = 0;
            float mn[2] = {}, mx[2] = {};
            if (get(rec + B_VALID, valid) && valid && get(rec + B_MIN, mn) && get(rec + B_MAX, mx) && mx[0] > mn[0] &&
                mx[1] > mn[1]) {
                b = {true, mn[0], mn[1], mx[0], mx[1]};
            }
            return b;
        }
        return b;
    }
};

inline constexpr float kPlacedEpsilon = 0.005f;

struct Default {
    bool known = false;
    float x = 0, y = 0;
};

inline bool placed(const Entry &e, const Default &d)
{
    if (!e.found)
        return false;
    if (!d.known)
        return true;
    auto apart = [](float a, float b) { return a - b > kPlacedEpsilon || b - a > kPlacedEpsilon; };
    return apart(e.x, d.x) || apart(e.y, d.y) || apart(e.scale, 1.0f) || !e.enabled;
}

// A slot the HUD editor hides from its canvas reads switched off while the editor is open, so the addon draws no
// preview over the elements under it; in a session it reads as placed.
inline Entry shown_in_editor(Entry e, bool editor_open, bool hidden)
{
    if (editor_open && hidden)
        e.enabled = false;
    return e;
}

struct Pick {
    uint32_t key = 0;
    const char *layout = nullptr;
    const char *current = nullptr;
    bool fell_back = false;
    bool absent = false;
};

template <class Mem>
Pick pick(const Reader<Mem> &r, uintptr_t data, uintptr_t ctrl, const std::string &slot_key, const Default &def, bool editing)
{
    Pick p;
    const char *current = nullptr;
    uint32_t current_key = 0;
    if (ctrl) {
        for (const char *l : kLayouts) {
            uint32_t ek = djb2(std::string(l) + slot_key);
            if (r.layout_has(data, ctrl, ek)) {
                current = l;
                current_key = ek;
                break;
            }
        }
    }
    p.current = current;
    Entry cur;
    if (editing && !current && r.layout_record(data, ctrl)) {
        p.absent = true;
        return p;
    }
    if (current) {
        cur = r.entry(data, current_key);
        if (placed(cur, def) || editing) {
            if (cur.found) {
                p.key = current_key;
                p.layout = current;
            }
            return p;
        }
    }
    uint32_t first_found = 0;
    const char *first_found_layout = nullptr;
    for (const char *l : kLayouts) {
        if (l == current)
            continue;
        uint32_t ek = djb2(std::string(l) + slot_key);
        Entry e = r.entry(data, ek);
        if (placed(e, def)) {
            p.key = ek;
            p.layout = l;
            p.fell_back = current != nullptr;
            return p;
        }
        if (!first_found && e.found) {
            first_found = ek;
            first_found_layout = l;
        }
    }
    if (cur.found) {
        p.key = current_key;
        p.layout = current;
    } else if (first_found) {
        p.key = first_found;
        p.layout = first_found_layout;
    }
    return p;
}

}
