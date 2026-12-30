#pragma once

#include <cstddef>
#include <cstdint>
#include <string>

namespace runtime::myteam_vehicle {

constexpr uint64_t FRAME_CONTAINER = 0x30;
constexpr uint64_t FRAME_INDEX = 0x38;
constexpr uint64_t FRAME_STAT_ID = 0x44;
constexpr uint64_t FRAME_LABEL = 0xb8;
constexpr uint64_t ROW_INDEX = 0x200;
constexpr uint32_t STAT_ID_MASK = 0x3fff;
constexpr size_t LABEL_CHARS = 0x100;
constexpr size_t LOG_LABELS = 32;

inline bool row_missing(int32_t index) { return index < 0; }

inline uint32_t stat_id(uint32_t saved) { return saved & STAT_ID_MASK; }

struct KnownAddon {
    const char *prefix;
    const char *name;
    const char *id;
};

inline constexpr KnownAddon KNOWN_ADDONS[] = {
    {"myteam_mes_", "More Engine Suppliers", "mildtdesign.more-engine-suppliers"},
};

inline const KnownAddon *addon_for(const std::string &label)
{
    for (const KnownAddon &a : KNOWN_ADDONS)
        if (label.rfind(a.prefix, 0) == 0)
            return &a;
    return nullptr;
}

enum class Row { present, missing, unknown };

struct Skip {
    uint64_t container = 0;
    uint64_t index = 0;
    uint32_t stat_id = 0;
    std::string label;
    bool left = false;
};

enum class Outcome { kept, skipped, left };

// A car no stock placeholder can be made for is skipped only when core skipped it before the keep took any prefix
// (`droppable`); any other is left to the game, which faults on it and leaves the save as it is.
template <class Keep> Outcome settle(bool droppable, Keep keep)
{
    if (keep())
        return Outcome::kept;
    return droppable ? Outcome::skipped : Outcome::left;
}

template <class Mem> bool skip_base(Mem &mem, uint64_t rsp, uint64_t row, Skip &out)
{
    out.left = false;
    int32_t index = 0;
    if (!mem.i32(row + ROW_INDEX, index) || !row_missing(index))
        return false;
    uint64_t container = 0, base = 0, label = 0;
    uint32_t saved = 0;
    if (!mem.u64(rsp + FRAME_CONTAINER, container) || !container || !mem.u64(rsp + FRAME_INDEX, base) ||
        !mem.u32(rsp + FRAME_STAT_ID, saved))
        return false;
    out.container = container;
    out.index = base;
    out.stat_id = stat_id(saved);
    out.label.clear();
    bool named = mem.u64(rsp + FRAME_LABEL, label) && label && mem.text(label, out.label) && !out.label.empty();
    if (!named)
        out.label = "(unreadable)";
    if (!named || mem.vehicle_row(out.label) != Row::missing) {
        out.left = true;
        return false;
    }
    return true;
}

}
