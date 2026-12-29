#include "core/guards/mid_hook.hpp"
#include "core/guards/session/audio_zone_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>
#include <cstring>

// Track audio zones without entries (the track audio update, F1_25.exe+0xa04dc0 on Steam build 26566308).
//
// The update finds the track node nearest a car and wraps its index by the number of zone entries of the node's line,
// without a check for none: a division by zero at F1_25.exe+0xa0d88e.
//
// The hook sits where that count is complete. With no entries it takes the branch the update takes when it finds no
// node. Nothing is written to the game, so a line that has entries, or gets them later, is handled by the game as usual.
//
// SWOFTY_AUDIO_ZONE_GUARD=0 turns it off.

namespace {

namespace az = runtime::audio_zone;
namespace mem = swofty::mem;

const runtime::Sig S_WRAP{"site_Snd_TrackZoneUpdate_Wrap", az::WRAP, 0xa0d832, runtime::Sig::addr, 0, az::WRAP_AT, 0};
const runtime::Sig S_NO_NODE{"site_Snd_TrackZoneUpdate_NoNode",
                             az::NO_NODE,
                             0xa0dc71,
                             runtime::Sig::rel32,
                             az::NO_NODE_AT,
                             az::NO_NODE_DISP_AT,
                             az::NO_NODE_LEN};

safetyhook::MidHook h_wrap;
uintptr_t no_node = 0;
std::atomic<bool> told{false};

struct Game {
    bool u64(uint64_t a, uint64_t &out) { return mem::read(static_cast<uintptr_t>(a), out); }
};

void wrap(safetyhook::Context &c)
{
    if (!az::empty_line(c.r8, c.rax))
        return;
    c.rip = no_node;
    if (told.load(std::memory_order_relaxed) || told.exchange(true))
        return;
    Game game;
    uint64_t self = 0, table = 0;
    if (!game.u64(c.rsp + az::THIS_AT_RSP, self) || !game.u64(self + az::TABLE_AT, table))
        table = 0;
    swofty::log("[session] track audio guard: a track line has no zone entries (line 0 holds %llu, line 1 holds %llu); the "
                "track audio step that would divide by zero is skipped",
                (unsigned long long)(table ? az::entries(game, table, 0) : 0),
                (unsigned long long)(table ? az::entries(game, table, 1) : 0));
}

uintptr_t site()
{
    const uintptr_t at = runtime::find(S_WRAP, "track audio guard", "session");
    no_node = runtime::find(S_NO_NODE, "track audio guard", "session");
    if (!at || !no_node || !mem::readable(no_node, sizeof az::NO_NODE_HEAD) ||
        std::memcmp(reinterpret_cast<const void *>(no_node), az::NO_NODE_HEAD, sizeof az::NO_NODE_HEAD) != 0) {
        swofty::log("[session] track audio guard off: this build does not resolve the track audio update");
        return 0;
    }
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[session] track audio guard",
    .env = "SWOFTY_AUDIO_ZONE_GUARD",
    .site = site,
    .destination = wrap,
    .hook = h_wrap,
    .armed = "a track line without zone entries is skipped instead of dividing by zero",
};

}

SWOFTY_MID_HOOK_GUARD(audio_zones, "track audio guard", spec)
