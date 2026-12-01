#pragma once
#include <cstddef>
#include <cstdint>
#include <optional>
#include <string>
#include <vector>

#include "core/frontend/name_hash.hpp"

// The addon rows of the race MFD (hud.mfd_rows): which rows a launch has, in the slots the launcher's UI build gave
// them (packages/core/src/games/f1_25/ui/addons_page.rs page_rows), and what the player's left and right do to them.
namespace frontend::mfd_rows {

enum class Page { pit_settings, car_settings, addon, unknown };

inline constexpr size_t STOCK_PAGE_ROWS = 4, ADDON_PAGE_ROWS = 12;
inline constexpr size_t MAX_ROWS = 2 * STOCK_PAGE_ROWS + ADDON_PAGE_ROWS;
inline constexpr size_t TEXT_BYTES = 16, LABEL_BYTES = 24;
inline constexpr uint32_t TONES = 4;
inline constexpr const char *TONE_NAMES[TONES] = {"white", "green", "amber", "red"};

enum Code : int { OK = 0, NO_ROW = 1, BAD_VALUE = 2, OFF = 3 };

struct RowSpec {
    std::string id, page;
    std::vector<std::string> values;
    uint32_t value = 0;
    bool read_only = false;
};

struct AddonSpec {
    std::string id;
    bool enabled = true;
    bool has_page = false;
    std::vector<RowSpec> rows;
    bool pit_info = false;
};

// The pit graphics' info line (hud.pit_info): hidden while its label is empty.
struct PitInfo {
    std::string label, value;
    uint32_t tone = 0;
    bool dirty = false;
};

inline constexpr const char *PIT_DATA = "ui_menu_data.swofty.pit_info";

struct Row {
    std::string addon, id;
    Page page = Page::unknown;
    std::vector<std::string> values;
    uint32_t value = 0;
    bool read_only = false;
    std::string text;
    uint32_t tone = 0;
    bool dirty = false;
};

inline Page page_of(const std::string &name)
{
    return name == "pit_settings"   ? Page::pit_settings
           : name == "car_settings" ? Page::car_settings
           : name == "addon"        ? Page::addon
                                    : Page::unknown;
}

inline size_t capacity(Page p) { return p == Page::addon ? ADDON_PAGE_ROWS : p == Page::unknown ? 0 : STOCK_PAGE_ROWS; }

inline std::vector<Row> select(const std::vector<AddonSpec> &addons)
{
    const AddonSpec *owner = nullptr;
    for (auto &a : addons)
        if (a.enabled && a.has_page) {
            owner = &a;
            break;
        }
    size_t used[3] = {};
    std::vector<Row> out;
    for (auto &a : addons) {
        if (!a.enabled)
            continue;
        for (auto &r : a.rows) {
            Page p = page_of(r.page);
            if (p == Page::unknown || r.values.empty() || used[size_t(p)] >= capacity(p))
                continue;
            if (p == Page::addon && owner != &a)
                continue;
            used[size_t(p)]++;
            uint32_t v = r.value < r.values.size() ? r.value : 0;
            out.push_back({a.id, r.id, p, r.values, v, r.read_only, {}, 0});
        }
    }
    return out;
}

inline std::string data_path(size_t slot) { return "ui_menu_data.swofty.mfd_r" + std::to_string(slot); }

inline std::string entry_name(size_t slot) { return "swofty_mfd_" + std::to_string(slot); }

inline const char *panel(Page p)
{
    switch (p) {
    case Page::pit_settings:
        return "pit_settings_panel";
    case Page::car_settings:
        return "car_settings_panel";
    default:
        return nullptr;
    }
}

// The game's own list for a stock page: Hud_CarSettingsMfdVm_Init and the pit settings init make it with
// Vm_GetOrCreate_ListChild(panel, "settings_list"), then one Vm_GetOrCreate_ChildNode entry per setting.
inline std::string list_path(Page p)
{
    return std::string("view_model_data.hud.content.mfd_complete.mfd.attacher.") + panel(p) + ".settings_list";
}

// A list node's children sit in a pointer array at +0x40..+0x48 (Vm_Find_ChildNodeByNameHash).
inline constexpr size_t LIST_BEGIN = 0x40, LIST_END = 0x48;

inline size_t list_count(uintptr_t begin, uintptr_t end)
{
    if (!begin || end < begin || (end - begin) % sizeof(void *) || end - begin > 256 * sizeof(void *))
        return 0;
    return (end - begin) / sizeof(void *);
}

inline constexpr const char *PAGE_DATA = "ui_menu_data.swofty";
inline constexpr const char *PAGE_LIST = "mfd_list";
inline constexpr const char *PAGE_SELECTION = "mfd_page_current";

// The slot the addon page's list starts on: its first row the player can change, else its first row.
inline std::optional<size_t> first_selectable(const std::vector<Row> &rows, Page p)
{
    std::optional<size_t> first;
    for (size_t k = 0; k < rows.size(); k++) {
        if (rows[k].page != p)
            continue;
        if (!rows[k].read_only)
            return k;
        if (!first)
            first = k;
    }
    return first;
}

inline std::string command(size_t slot, bool right)
{
    return "swofty_mfd_" + std::to_string(slot) + (right ? "_right" : "_left");
}

struct Press {
    size_t slot;
    bool right;
};

struct Commands {
    std::vector<std::pair<uint32_t, Press>> hashes;

    explicit Commands(size_t rows)
    {
        for (size_t k = 0; k < rows; k++)
            for (bool right : {false, true})
                hashes.push_back({name_hash::djb2(command(k, right)), {k, right}});
    }

    std::optional<Press> find(uint32_t hash) const
    {
        for (auto &[h, p] : hashes)
            if (h == hash)
                return p;
        return std::nullopt;
    }
};

struct Step {
    bool changed = false, pressed = false;
    uint32_t old_value = 0, new_value = 0;
};

// Left and right move one value and stop at the ends; a row with one value is an action row, which they press.
inline Step step(Row &r, bool right)
{
    Step s{false, false, r.value, r.value};
    if (r.read_only || r.values.empty())
        return s;
    if (r.values.size() == 1) {
        s.pressed = true;
        return s;
    }
    uint32_t last = uint32_t(r.values.size() - 1);
    uint32_t next = right ? (r.value < last ? r.value + 1 : last) : (r.value > 0 ? r.value - 1 : 0);
    s.changed = next != r.value;
    r.value = s.new_value = next;
    if (s.changed) {
        r.text.clear();
        r.dirty = true;
    }
    return s;
}

inline Row *find(std::vector<Row> &rows, const std::string &addon, const std::string &id)
{
    for (auto &r : rows)
        if (r.addon == addon && r.id == id)
            return &r;
    return nullptr;
}

inline int set_value(Row &r, uint32_t index)
{
    if (index >= r.values.size())
        return BAD_VALUE;
    if (index != r.value || !r.text.empty())
        r.dirty = true;
    r.value = index;
    r.text.clear();
    return OK;
}

inline bool plain_text(const std::string &t, size_t max = TEXT_BYTES)
{
    if (t.size() > max)
        return false;
    for (unsigned char c : t)
        if (c < 0x20 || c == 0x7f)
            return false;
    return true;
}

inline int set_text(Row &r, const std::string &text)
{
    if (!plain_text(text))
        return BAD_VALUE;
    if (text != r.text)
        r.dirty = true;
    r.text = text;
    return OK;
}

inline int set_tone(Row &r, uint32_t tone)
{
    if (tone >= TONES)
        return BAD_VALUE;
    if (tone != r.tone)
        r.dirty = true;
    r.tone = tone;
    return OK;
}

inline bool pit_info_declared(const std::vector<AddonSpec> &addons, const std::string &addon)
{
    for (auto &a : addons)
        if (a.id == addon)
            return a.enabled && a.pit_info;
    return false;
}

inline int set_pit_info(PitInfo &p, const std::string &label, const std::string &value, uint32_t tone)
{
    if (!plain_text(label, LABEL_BYTES) || !plain_text(value) || tone >= TONES)
        return BAD_VALUE;
    std::string v = label.empty() ? std::string() : value;
    if (label != p.label || v != p.value || tone != p.tone)
        p.dirty = true;
    p.label = label;
    p.value = v;
    p.tone = tone;
    return OK;
}

inline const std::string &shown(const Row &r)
{
    static const std::string none;
    if (!r.text.empty())
        return r.text;
    return r.value < r.values.size() ? r.values[r.value] : none;
}

}
