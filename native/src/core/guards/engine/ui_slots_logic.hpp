#pragma once
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <string>

namespace runtime::ui_slots {

constexpr uint32_t LAST_INDEX = 0xffff;
constexpr uintptr_t HOOK_AT = 3, EXIT_AT = 0x2d;
constexpr uintptr_t NODE_CHILDREN = 0x178, NODE_SLOT = 0x1a8;
constexpr uintptr_t LIST_BEGIN = 0x8, LIST_END = 0x10, SLOT_CHILD_COUNT = 9;

struct Tally {
    static constexpr uint64_t FIRST = 3, EVERY = 600;
    std::atomic<uint64_t> stopped{0};

    bool hit(uint64_t &n)
    {
        n = stopped.fetch_add(1, std::memory_order_relaxed) + 1;
        return n <= FIRST || n % EVERY == 0;
    }
};

struct Notice {
    static constexpr uint64_t SAME_OPENING_MS = 5000;
    std::atomic<uint64_t> told_at{0};

    bool due(uint64_t now)
    {
        uint64_t never = 0;
        return told_at.compare_exchange_strong(never, now ? now : 1);
    }

    void opened(uint64_t now)
    {
        uint64_t told = told_at.load();
        if (told && now - told >= SAME_OPENING_MS)
            told_at.compare_exchange_strong(told, 0);
    }
};

constexpr const char *TITLE = "Not everything is shown";

inline std::string turn_off(const std::string &hud_editor)
{
    size_t from = hud_editor.find("Turn ");
    size_t to = from == std::string::npos ? from : hud_editor.find(" off in this profile", from);
    if (to == std::string::npos)
        return "some add-ons";
    std::string what = hud_editor.substr(from + 5, to - from - 5);
    return what.rfind("some of ", 0) == 0 ? "some of them" : what;
}

inline std::string body(const std::string &hud_editor)
{
    std::string names;
    bool several = false;
    size_t at = hud_editor.find(" together make ");
    if (at != std::string::npos)
        several = true;
    else
        at = hud_editor.find(" makes ");
    if (at != std::string::npos)
        names = hud_editor.substr(0, at);
    const std::string lead = "Some parts of this screen aren't shown: ";
    std::string why =
        names.empty() ? "your add-ons make it too big" : names + (several ? " together are" : " is") + " too big for it";
    return lead + why + ". Turn " + turn_off(hud_editor) + " off in the launcher to see them all.";
}

inline bool fits(uint32_t index) { return index <= LAST_INDEX; }

inline size_t unslot(uintptr_t node)
{
    *reinterpret_cast<uintptr_t *>(node + NODE_SLOT) = 0;
    size_t nodes = 1;
    uintptr_t list = *reinterpret_cast<const uintptr_t *>(node + NODE_CHILDREN);
    if (!list)
        return nodes;
    auto child = *reinterpret_cast<const uintptr_t *const *>(list + LIST_BEGIN);
    auto end = *reinterpret_cast<const uintptr_t *const *>(list + LIST_END);
    for (; child != end; ++child)
        nodes += unslot(*child);
    return nodes;
}

inline size_t drop(const uintptr_t *child, const uintptr_t *end, uint8_t *slot, uint32_t kept)
{
    slot[SLOT_CHILD_COUNT] = static_cast<uint8_t>(kept);
    size_t nodes = 0;
    for (; child != end; ++child)
        nodes += unslot(*child);
    return nodes;
}

}
