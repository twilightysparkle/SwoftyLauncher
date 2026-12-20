#include "core/guards/guard.hpp"
#include "core/guards/session/camera_target_key_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <cstdint>

// Camera target key guard (re/bindings/game/site_Game_CameraTargetKeyReadA.json to ReadD.json).
//
// The racing camera manager (the global at Steam 26566308 0x146cc5ab0) keeps a table of the cars the cameras can
// follow, at manager + 0x38: 16-byte {vehicle, key} entries between +0x28 and +0x30 of that object. Four camera event
// handlers (Steam 26566308 0x144550cf0, 0x144551bd0, 0x1445521d0 and 0x144553010) find the entry for an event's
// entity GUID by walking it. Each loads an entry's key, reads key + 8 (the entity) and compares the entity's GUID at
// +0x88, using a default GUID when the entity is null, and none of them tests the key. During a session change the
// table can hold entries whose key is not bound yet: ACCESS_VIOLATION reading 0x8 at F1_25.exe+0x4550d4d about 1.3
// seconds after a session ended, on the loading screen, when a collision camera shake event queued by the finished
// race was dispatched (F1-XEGUEH, three reports; the dump held 9 entries, all with a null key).
//
// At each handler's key read the guard points a null key at a block of zeros, so the loop reads a null entity, takes
// its own default-GUID path and goes on to the next entry. An event whose entity GUID is not that of a table entry
// finds nothing, as it does for any car the table lacks, and the handler returns by its own not-found path. A bound
// key runs the game's code unchanged. The four handlers are guarded together: the set arms only when all four sites
// resolve, so the table is never half guarded.
//
// SWOFTY_CAMERA_TARGET_KEY_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace ctk = runtime::camera_target_key;

constexpr const char *MIXIN = "swofty_core.dll (camera target key guard)";
constexpr const char *SITE_A = "site_Game_CameraTargetKeyReadA";
constexpr const char *SITE_B = "site_Game_CameraTargetKeyReadB";
constexpr const char *SITE_C = "site_Game_CameraTargetKeyReadC";
constexpr const char *SITE_D = "site_Game_CameraTargetKeyReadD";

alignas(16) uint8_t zero_block[ctk::BLOCK_BYTES] = {};
guards::LogFirst<ctk::LOG_FIRST> unbound_keys{"sessions"};

void note(char handler)
{
    if (auto line = unbound_keys.note())
        swofty::log("[camera] a camera event handler (%c) found a target table entry with no key, as happens right after a "
                    "session ends; the entry is read as having no entity instead of faulting%s",
                    handler, line.tail);
}

uint64_t read_key(uint64_t key, char handler)
{
    if (!ctk::unbound(key))
        return key;
    note(handler);
    return ctk::key_to_read(key, reinterpret_cast<uint64_t>(zero_block));
}

void key_a(SwoftyContext *c) { c->rdx = read_key(c->rdx, 'A'); }
void key_b(SwoftyContext *c) { c->rbx = read_key(c->rbx, 'B'); }
void key_c(SwoftyContext *c) { c->rbx = read_key(c->rbx, 'C'); }
void key_d(SwoftyContext *c) { c->r14 = read_key(c->r14, 'D'); }

guards::SiteGuard guard{guards::CoreSetId::camera_target_key,
                        {
                            .set = MIXIN,
                            .name = "[camera] target key guard",
                            .env = "SWOFTY_CAMERA_TARGET_KEY_GUARD",
                            .needs = {SITE_A, SITE_B, SITE_C, SITE_D},
                            .mixins = {{SITE_A, SWOFTY_MIXIN_SITE, 100, (void *)&key_a, nullptr},
                                       {SITE_B, SWOFTY_MIXIN_SITE, 100, (void *)&key_b, nullptr},
                                       {SITE_C, SWOFTY_MIXIN_SITE, 100, (void *)&key_c, nullptr},
                                       {SITE_D, SWOFTY_MIXIN_SITE, 100, (void *)&key_d, nullptr}},
                            .armed = "a camera target table entry with no key is read as having no entity instead of "
                                     "faulting after a session ends",
                        }};

}
