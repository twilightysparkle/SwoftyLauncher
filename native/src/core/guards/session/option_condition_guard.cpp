#include "core/guards/mid_hook.hpp"
#include "core/guards/session/option_condition_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <mutex>
#include <string>

// Option restriction condition guard (the walk of an option's restriction conditions at F1_25.exe+0x2abe790 on Steam
// build 26566308, 0x2abc3d0 on 1.0.141).
//
// An option holds the conditions that switch a group of restrictions on in a vector of 0x48 byte entries at +0x148,
// each a variant of a bit mask of the option's values or a range of them (index at +0x28). Setting the option walks
// them and throws std::bad_variant_access on any other index, which nothing catches: one session faulted so about 10 s
// after a replay was opened. Which option it was, and how the entry got that way, is not known. The game's own parser
// only writes 0 and 1.
//
// The walk reads the vector's start and end once. An entry can set other options, and a list that grows and moves
// under the walk leaves it reading the freed block, where an index of 0 or 1 would have it follow a stale group
// pointer. So the hook is on the first instruction that reads an entry, and tests the entry against the list as it is
// now before anything is read from it. A list that moved ends the walk at the loop's own exit, which reloads the
// option from the stack and reads only the value (edi) and stack slots besides. An index the game would throw on goes
// on to the next entry, the way the walk leaves a condition whose state has not changed: the entry, its applied flag
// and its group's count are left alone, and no register or stack slot the loop reads later is set on the way there.
// Each is logged once.
//
// SWOFTY_OPTION_CONDITION_GUARD=0 turns it off.

namespace {

namespace oc = runtime::option_condition;

const runtime::Sig S_KIND{"site_Game_Option_ConditionKind",
                          "49 83 C5 48 49 39 ED 0F 84 ?? ?? ?? ?? C4 C1 78 10 45 20 C5 F8 29 44 24 50 0F B6 44 24 58 83 F8 01 "
                          "74 ?? 85 C0 0F 85",
                          0x2abc448,
                          runtime::Sig::addr,
                          0,
                          0,
                          0};
constexpr uintptr_t ENTRY_READ = 0xd;

safetyhook::MidHook h_kind;
uintptr_t next_entry = 0, walk_exit = 0;
thread_local oc::Walks walks;
std::mutex lock;
oc::Seen seen;

std::string option_name(uintptr_t option, int &id)
{
    id = -1;
    uintptr_t slot = swofty::api && swofty::api->resolve ? swofty::api->resolve("g_Game_OptionsStore") : 0, store = 0, begin = 0,
              end = 0;
    if (!slot || !swofty::mem::read(slot, store) || !swofty::mem::read(store + oc::STORE_OPTIONS, begin) ||
        !swofty::mem::read(store + oc::STORE_OPTIONS_END, end) || !begin || end <= begin ||
        (end - begin) / oc::STORE_STRIDE > oc::MAX_OPTIONS)
        return "unknown";
    for (uintptr_t at = begin; at < end; at += oc::STORE_STRIDE) {
        uintptr_t held = 0, text = 0;
        if (!swofty::mem::read(at + oc::STORE_OPTION, held) || held != option)
            continue;
        id = int((at - begin) / oc::STORE_STRIDE);
        std::string out;
        if (swofty::mem::read(at, text))
            for (size_t i = 0; i < oc::MAX_NAME; i++) {
                char ch = 0;
                if (!swofty::mem::read(text + i, ch) || ch < 0x20 || ch > 0x7e)
                    break;
                out += ch;
            }
        return out.empty() ? "unnamed" : out;
    }
    return "unknown";
}

bool first_time(uintptr_t option, uintptr_t entry)
{
    std::lock_guard<std::mutex> g(lock);
    return seen.fresh(option, entry);
}

void report(oc::Step step, uintptr_t option, uintptr_t entry, uintptr_t begin, uintptr_t end)
{
    if (!first_time(option, step == oc::Step::leave ? 0 : entry))
        return;
    int id = -1;
    const std::string name = option_name(option, id);
    const std::string replay = oc::replay.text(int64_t(GetTickCount64()));
    if (step == oc::Step::leave)
        swofty::log("[options] option %s (id %d): its restriction condition list moved while it was walked; the rest of "
                    "the walk is left out. Add-on restriction lift on this option: %s. Replay: %s",
                    name.c_str(), id, oc::lifted.has(option), replay.c_str());
    else
        swofty::log("[options] option %s (id %d): restriction %d has condition kind %u, which the game faults on; "
                    "skipped. Add-on restriction lift on this option: %s. Replay: %s",
                    name.c_str(), id, oc::index_of(entry, begin, end),
                    unsigned(*reinterpret_cast<const uint8_t *>(entry + oc::ENTRY_KIND)), oc::lifted.has(option), replay.c_str());
}

void condition_entry(safetyhook::Context &c)
{
    const uintptr_t option = *reinterpret_cast<const uintptr_t *>(c.rsp + oc::STACK_OPTION), entry = c.r13;
    const uintptr_t begin = *reinterpret_cast<const uintptr_t *>(option + oc::OPTION_ENTRIES),
                    end = *reinterpret_cast<const uintptr_t *>(option + oc::OPTION_ENTRIES_END);
    const oc::Step step = oc::step(entry, c.rbp, begin, end, walks.first_begin(c.rsp, c.rbp, entry, begin),
                                   [entry] { return *reinterpret_cast<const uint8_t *>(entry + oc::ENTRY_KIND); });
    const uintptr_t to = oc::redirect(step, next_entry, walk_exit);
    if (!to)
        return;
    c.rip = to;
    report(step, option, entry, begin, end);
}

uintptr_t site()
{
    uintptr_t at = runtime::find(S_KIND, "restriction condition guard", "options");
    if (!at) {
        swofty::log("[options] restriction condition guard off: this build does not resolve the condition walk");
        return 0;
    }
    next_entry = at;
    walk_exit = oc::loop_exit(at, [](uintptr_t from, auto &to) { return swofty::mem::read(from, to); });
    if (!walk_exit) {
        swofty::log("[options] restriction condition guard off: the condition walk's exit is not the code expected on this "
                    "build");
        return 0;
    }
    return at + ENTRY_READ;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[options] restriction condition guard",
    .env = "SWOFTY_OPTION_CONDITION_GUARD",
    .site = site,
    .destination = condition_entry,
    .hook = h_kind,
    .armed = "a restriction condition of an unknown kind is skipped and a moved condition list ends its walk, instead of "
             "faulting",
};

}

SWOFTY_MID_HOOK_GUARD(option_condition, "restriction condition guard", spec)
