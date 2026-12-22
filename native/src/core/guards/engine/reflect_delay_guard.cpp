#include "core/guards/engine/reflect_delay_logic.hpp"
#include "core/guards/mid_hook.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstring>
#include <utility>

// Reflection delay guard (Wwise Reflect, the early reflections plugin; re/db/functions.tsv Snd_AkReflectFX_*).
//
// The game mirrors a car in its walls and hands each mirror image to Reflect, which delays that reflection by the extra
// path over the speed of sound and grows a delay line in AUDIO_WWISE to hold it. No distance is too far for it. On the
// add-on Nordschleife a car on the far side of the lap was mirrored in the pit walls, 11 to 13 km away: lines of 33 to
// 37 s (6 to 7 MB each), and the heap ran out (two reports, both "Ne heap error 0xc in heap 'AUDIO_WWISE'").
//
// At the two places Reflect works out a reflection's delay in samples (xmm7 for new data from the game, xmm2 when only
// the listener moved; rsi = the plugin), a delay past the limit is held at the limit and the reflection's level is set
// to 0: it is not heard, rather than heard at the wrong time. The limit is above the longest reflection the stock
// tracks' geometry can make (under 6.9 km of extra path, Melbourne), so their sound is unchanged.
//
// The listener update's hook does nothing unless the new data's went in as well, so the guard is both or neither.
//
// Both run on the audio thread, so they only count. The count is logged as the session ends.
// SWOFTY_REFLECT_DELAY_GUARD=0 turns it off.

namespace {

namespace rd = runtime::reflect_delay;

const runtime::Sig S_NEW{"site_Snd_ReflectDelayNew",
                         "F3 0F 59 F8 F3 0F 5E B8 DC 00 00 00 E8 ?? ?? ?? ?? 80 7D 08 00 48 8B D8",
                         0x4cd3651,
                         runtime::Sig::addr,
                         0,
                         0x11,
                         0};

const runtime::Sig S_UPDATE{
    "site_Snd_ReflectDelayUpdate", "F3 0F 5E 90 DC 00 00 00 48 8D 43 24 48 89 44 24 20", 0x4cd3a92, runtime::Sig::addr, 0, 8, 0};

rd::Dropped dropped;
safetyhook::MidHook h_new;
safetyhook::MidHook h_update;

bool limit(safetyhook::Context &c, float &frames, uintptr_t level)
{
    uint32_t rate = *reinterpret_cast<const uint32_t *>(c.rsi + 0x64);
    if (!rd::too_far(frames, rate))
        return false;
    uintptr_t params = *reinterpret_cast<const uintptr_t *>(c.rsi + 8);
    dropped.note(rd::extra_metres(frames, rate, *reinterpret_cast<const float *>(params + 0xdc)));
    frames = rd::limit_frames(rate);
    *reinterpret_cast<float *>(level) = 0.0f;
    return true;
}

void new_delay(safetyhook::Context &c) { limit(c, c.xmm7.f32[0], c.r13 + c.r14 + rd::NEW_RECORD_STRIDE_LEVEL); }

void update_delay(safetyhook::Context &c)
{
    if (h_new)
        limit(c, c.xmm2.f32[0], c.rbx + rd::UPDATE_LEVEL_FROM_RBX);
}

uintptr_t site()
{
    uintptr_t at = runtime::find(S_NEW, "reflection delay guard", "audio");
    uintptr_t update_at = runtime::find(S_UPDATE, "reflection delay guard", "audio");
    if (!at || !update_at) {
        swofty::log("[audio] reflection delay guard off: this build does not resolve both delay sites");
        return 0;
    }
    auto update = safetyhook::MidHook::create(reinterpret_cast<void *>(update_at), update_delay);
    if (!update) {
        swofty::log("[audio] reflection delay guard off: the listener update could not be guarded");
        return 0;
    }
    h_update = std::move(*update);
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[audio] reflection delay guard",
    .env = "SWOFTY_REFLECT_DELAY_GUARD",
    .site = site,
    .destination = new_delay,
    .hook = h_new,
    .armed = "a reflection more than 21 s behind its sound is muted and its delay line is held at 21 s",
};

}

namespace runtime {

void reflect_delay_flow(uint32_t to, const char *name)
{
    if (to != 3 || !name || std::strcmp(name, "StateSession"))
        return;
    uint64_t times = 0;
    uint32_t metres = 0;
    if (dropped.take(times, metres))
        swofty::log("[audio] reflection delay: %llu update(s) of a too distant reflection muted in this session, the "
                    "longest %u m behind the direct sound",
                    (unsigned long long)times, metres);
}

}

SWOFTY_MID_HOOK_GUARD(reflect_delay, "reflection delay guard", spec)
