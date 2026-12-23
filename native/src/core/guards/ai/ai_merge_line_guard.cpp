#include "core/apply/moments.hpp"
#include "core/guards/ai/ai_merge_line_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>
#include <cstring>
#include <string>

// AI merge line guard (re/bindings/ai/site_Ai_MergeLine_WalkStep.json).
//
// The behaviour test that merges a car back to the racing line (F1_25.exe+0x64c0b0 on Steam build 26566308, +0x64cac0 on EA App 1.0.145) walks the
// line's corner list from the car's next corner until it finds one whose +0x28 is the value it wants. The next corner
// is the first list entry past the current one's distance, so on a closed line the list wraps, and a list that never
// gives a wanted corner is walked for ever: every AI job worker ends up there and the game freezes.
//
// The walk is ended after one pass over the corner list or one line length, whichever comes first, through the
// function's own exit from the walk, which it takes both when it has the corner it wants and when there is no next one.
// A walk that ends by itself runs the game's code unchanged. Why a
// list gives no wanted corner is not known, so the line logged says what the list holds.
//
// The function is the same, instruction for instruction, on Steam build 26566308 and EA App 1.0.145. It has not been
// read on any other build, so the guard stays off there.
//
// SWOFTY_AI_MERGE_LINE_GUARD=0 turns it off.

namespace {

constexpr const char *MIXIN = "swofty_core.dll (ai merge line guard)";
constexpr const char *START = "site_Ai_MergeLine_WalkStart";
constexpr const char *STEP = "site_Ai_MergeLine_WalkStep";
constexpr const char *DONE = "site_Ai_MergeLine_WalkDone";
constexpr uintptr_t SPLINE_CLOSED = 0x88;

namespace aml = runtime::ai_merge_line;
namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace bp = runtime::build_proof;

uintptr_t done = 0;
thread_local aml::Walk walk;
std::atomic<uint64_t> said{UINT64_MAX};

void walk_start(SwoftyContext *) { walk = {}; }

bool read_bytes(uint64_t at, void *out, size_t n)
{
    if (!mem::readable(uintptr_t(at), n))
        return false;
    std::memcpy(out, reinterpret_cast<const void *>(at), n);
    return true;
}

void walk_step(SwoftyContext *c)
{
    const uint32_t entries = uint32_t(c->r8);
    const aml::Limit limit = aml::advance(walk, entries, c->xmm0.f32[0], c->xmm7.f32[0]);
    if (limit == aml::Limit::none)
        return;
    c->rip = done;
    const uint64_t session = runtime::session_serial();
    if (said.exchange(session) == session)
        return;
    uint8_t closed = 0;
    read_bytes(c->r15 + SPLINE_CLOSED, &closed, sizeof closed);
    const aml::Values values = aml::directions(read_bytes, c->rax, entries - (closed ? 1 : 0));
    const std::string track = swofty_core::apply::moments::loaded_session_track();
    swofty::log("[ai] merge line: ended a search for the next corner at %s on track %s after %u steps; the line has %u "
                "corner list entries, their +0x28 values: %s; the search wanted %u",
                aml::describe(limit), track.empty() ? "unknown" : track.c_str(), walk.steps, entries - (closed ? 1 : 0),
                values.text().c_str(), uint32_t(c->rbp));
}

class MergeLineGuard : public guards::SiteGuard {
public:
    using SiteGuard::SiteGuard;

private:
    bool admit() override
    {
        const bp::Build running = runtime::running_build();
        if (running == bp::Build::kb || running == bp::Build::steam_1_0_145 || running == bp::Build::ea_1_0_145)
            return true;
        swofty::log("[ai] merge line guard off: its code has not been read on this build");
        return false;
    }
};

MergeLineGuard guard{guards::CoreSetId::ai_merge_line_guard,
                     {
                         .set = MIXIN,
                         .name = "[ai] merge line guard",
                         .env = "SWOFTY_AI_MERGE_LINE_GUARD",
                         .keeps = {{DONE, &done}},
                         .needs = {START, STEP, DONE},
                         .mixins = {{START, SWOFTY_MIXIN_SITE, 100, (void *)&walk_start, nullptr},
                                    {STEP, SWOFTY_MIXIN_SITE, 100, (void *)&walk_step, nullptr}},
                         .armed = "a search for the next corner stops after one pass of the line's corner list or one "
                                  "line length",
                     }};

}
