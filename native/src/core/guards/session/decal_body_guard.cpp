#include "core/guards/career/myteam_vehicle_heal_logic.hpp"
#include "core/guards/mid_hook.hpp"
#include "core/guards/session/decal_body_logic.hpp"
#include "core/guards/skips.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <mutex>
#include <string>

// Decal material guard (the decal service's update at F1_25.exe+0x1435950 on Steam build 26566308, +0x1435170 on the KB
// build).
//
// In eWaitForVehicleComponent (state 3) the service waits for the "body" entry of the car's material resource. It names
// that material from the car's model and livery, looks it up in the resource registry once (the call only finds, it loads
// nothing), keeps the handle at +0x1e8 and marks the lookup done at +0x1d0. A material that is not registered at that
// moment leaves the handle null and nothing asks again, so the scene that waits for the car never changes. Why a material
// is missing is not known.
//
// With the handle null and everything else state 3 waits for met for 10 s, the guard clears +0x1d0, so the game names and
// looks up the material again in the same tick: three tries, 10 s apart. A handle whose resource is not loaded or has no
// "body" entry, and a name the game has not built yet (+0x1d0 still 0, which it retries itself), are only logged after
// the same 10 s. Still null 10 s after the third try, the service goes to eReady, as the game's own "Skipping straight to ready"
// does for a component that does not bake; that car gets no baked decals.
//
// The hook sits on the update's start. SWOFTY_DECAL_BODY_GUARD=0 turns it off.

namespace {

namespace db = runtime::decal_body;
namespace mem = swofty::mem;
namespace mh = runtime::myteam_heal;

const runtime::Sig S_UPDATE{"site_Render_CustomisationDecal_ServiceUpdate",
                            "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC 38 02 00 00 0F B6 81 D8 00 00 00 FF C8 83 F8 09 "
                            "0F 87 ?? ?? ?? ?? 48 89 CE",
                            0x1435170,
                            runtime::Sig::addr,
                            0,
                            0,
                            0};

const runtime::Sig S_WAIT{
    "site_Render_CustomisationDecal_ComponentWait",
    "4C 8B 4E 08 4D 85 C9 0F 84 ?? ?? ?? ?? 41 80 B9 80 00 00 00 00 0F 84 ?? ?? ?? ?? 41 80 B9 A9 01 00 00 00 0F 84 ?? ?? "
    "?? ?? 48 83 BE D0 01 00 00 00 75 ?? 48 8D 8E 68 01 00 00 4C 8B 86 A0 00 00 00 48 8B 96 D0 00 00 00 E8 ?? ?? ?? ?? 48 "
    "89 F1 E8 ?? ?? ?? ?? 4C 8B 4E 08 49 8B B9 90 01 00 00 4D 8B B1 98 01 00 00 41 0F B6 99 A8 01 00 00",
    0x14363ef,
    runtime::Sig::addr,
    0,
    0,
    0};

const runtime::Sig S_FIND{"site_Render_CustomisationDecal_MaterialFind",
                          "4C 8D 81 D0 01 00 00 48 8B 88 68 22 00 00",
                          0x14376b3,
                          runtime::Sig::addr,
                          0,
                          0,
                          0};

const runtime::Sig S_HANDLE{
    "site_Render_CustomisationDecal_MaterialHandle",
    "48 8B 86 E8 01 00 00 48 8B 4C 24 28 48 39 C8 74 ?? 48 85 C0 74 ?? F0 FF 48 18 48 8B 4C 24 28 48 89 8E E8 01 00 00",
    0x14376cb,
    runtime::Sig::addr,
    0,
    0,
    0};

const runtime::Sig S_BODY{
    "site_Render_CustomisationDecal_BodyLookup",
    "48 8B 81 E8 01 00 00 48 85 C0 0F 84 ?? ?? ?? ?? 48 8B 40 28 48 85 C0 0F 84 ?? ?? ?? ?? 48 8B 70 30 48 85 F6 0F 84 ?? "
    "?? ?? ?? 48 8D 0D",
    0x14377b7,
    runtime::Sig::addr,
    0,
    0,
    0};

const runtime::Sig S_STATE{"site_Render_CustomisationDecal_ReadyState",
                           "C6 86 D8 00 00 00 09 80 BE DA 00 00 00 00",
                           0x1436ebb,
                           runtime::Sig::addr,
                           0,
                           0,
                           0};

safetyhook::MidHook h_update;
std::mutex lock;
db::Tracker tracker;
uintptr_t manager_slot = 0;
swofty_core::guards::LogFirst<32> tries_said("tries");
swofty_core::guards::LogFirst<32> skips_said("skips");
swofty_core::guards::LogFirst<32> resolved_said("resolved waits");
swofty_core::guards::LogFirst<32> reports_said("reports");

const auto read = [](uint64_t at, auto &to) { return mem::read(static_cast<uintptr_t>(at), to); };

struct Game {
    bool u64(uint64_t a, uint64_t &out) { return mem::read(static_cast<uintptr_t>(a), out); }

    bool text(uint64_t a, std::string &out) { return mem::c_string(static_cast<uintptr_t>(a), out, mh::LABEL_CHARS); }
};

std::string my_team_rows()
{
    Game game;
    uintptr_t manager = 0, entrants = 0;
    uint64_t begin = 0;
    size_t count = 0;
    if (!manager_slot || !mem::read(manager_slot, manager) || !manager ||
        !mem::read(manager + runtime::manager_entrants_system(), entrants) || !entrants ||
        !mh::slots(game, entrants, mh::KIND_CUSTOM, begin, count))
        return "not read";
    std::string out, name;
    for (size_t i = 0, listed = 0; i < count && i < mh::MAX_ID && listed < 8; i++) {
        uint64_t vehicle = 0;
        if (!game.u64(begin + i * mh::SLOT_SIZE + mh::SLOT_VEHICLE, vehicle) || !mh::label(game, vehicle, name))
            continue;
        out += (listed++ ? ", " : "") + std::to_string(i) + "='" + name + "'";
    }
    return out.empty() ? "none" : out;
}

void say(const char *what, uint32_t tries, uint64_t service, const char *tail)
{
    char name[db::NAME_MAX_CHARS] = {};
    db::material(read, service, name);
    const db::Handle h = db::handle(read, service);
    uint8_t vehicle = 0;
    uint16_t livery = 0;
    mem::read(static_cast<uintptr_t>(service + db::VEHICLE), vehicle);
    mem::read(static_cast<uintptr_t>(service + db::LIVERY), livery);
    const std::string career = runtime::snapshots_career_now();
    swofty::log("[session] decal material guard: %s %u for car %u, livery %u, material '%s', +0x1e8 0x%llx, handle+0x28 "
                "0x%llx, My Team vehicle rows: %s, career: %s%s",
                what, tries, unsigned(vehicle), unsigned(livery), name, (unsigned long long)h.handle,
                (unsigned long long)h.resource, my_team_rows().c_str(), career.empty() ? "none" : career.c_str(), tail);
}

const char *words(db::Cause cause)
{
    if (cause == db::Cause::not_loaded)
        return "resource not loaded, left to the game, tries made";
    if (cause == db::Cause::no_entry)
        return "no body entry in the material, left to the game, tries made";
    return "handle null and no name built yet, left to the game, tries made";
}

void update(safetyhook::Context &c)
{
    const uint64_t service = c.rcx;
    const db::Look look = db::look(read, service);
    db::Step step;
    {
        std::lock_guard<std::mutex> hold(lock);
        if (look.state != db::STATE_PART && tracker.idle())
            return;
        step = tracker.step(service, look, GetTickCount64());
    }
    if (step.act == db::Act::retry) {
        if (const swofty_core::guards::Line line = tries_said.note())
            say("handle null, looking the material up again, try", step.tries, service, line.tail);
        if (mem::readable(static_cast<uintptr_t>(service + db::REQUESTED), sizeof(uint64_t)))
            *reinterpret_cast<uint64_t *>(service + db::REQUESTED) = 0;
    } else if (step.act == db::Act::skip) {
        if (const swofty_core::guards::Line line = skips_said.note())
            say("handle null, skipped the bake after tries:", step.tries, service, line.tail);
        if (mem::readable(static_cast<uintptr_t>(service + db::STATE), sizeof(uint8_t)))
            *reinterpret_cast<uint8_t *>(service + db::STATE) = db::STATE_READY;
    } else if (step.act == db::Act::resolved) {
        if (const swofty_core::guards::Line line = resolved_said.note())
            say("the body entry resolves after try", step.tries, service, line.tail);
    } else if (step.act == db::Act::report) {
        if (const swofty_core::guards::Line line = reports_said.note())
            say(words(step.cause), step.tries, service, line.tail);
    }
}

uintptr_t site()
{
    const uintptr_t at = runtime::find(S_UPDATE, "decal material guard", "session");
    bool proven = at != 0;
    for (const runtime::Sig *proof : {&S_WAIT, &S_FIND, &S_HANDLE, &S_BODY, &S_STATE})
        proven = proven && runtime::find(*proof, "decal material guard", "session");
    if (!proven) {
        swofty::log("[session] decal material guard off: the decal service's material wait is not as it was proven to be on "
                    "this build");
        return 0;
    }
    manager_slot = swofty::api->resolve("g_Game_Manager");
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[session] decal material guard",
    .env = "SWOFTY_DECAL_BODY_GUARD",
    .site = site,
    .destination = update,
    .hook = h_update,
    .armed = "a car whose decal material is not found is looked up again, then goes on without its baked decals",
};

}

SWOFTY_MID_HOOK_GUARD(decal_body, "decal material guard", spec)
