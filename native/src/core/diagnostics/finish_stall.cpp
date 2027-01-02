#include "core/apply/moments.hpp"
#include "core/career/hub_calendar_logic.hpp"
#include "core/diagnostics/crash/stall_report.hpp"
#include "core/diagnostics/finish_stall_logic.hpp"
#include "core/diagnostics/session_freeze.hpp"
#include "core/frontend/view_state.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstring>
#include <mutex>
#include <set>
#include <string>

// A race that ends or starts and then shows nothing, logged once each per session and given a load-stall report
// (finish_stall_logic.hpp):
//   [finish-stall]  after the flag a flow state stays Entering for 60 s with no cutscene or replay
//   [hub-stall]     the career hub closed inside a race weekend and 180 s pass with no cutscene or driving camera
// Time counts only while frames are drawn, the game is not paused and no loading screen is up. For the three session
// location load states the line also gives the values their update waits on; they are found by that update function, so
// a build where it is not found exactly once gets the line without them. The first sighting of a state without a name
// logs its vtable. It reads only. SWOFTY_FINISH_STALL_LOG=0 turns it off.

namespace {

namespace fs = runtime::finish_stall;
namespace mem = swofty::mem;

const runtime::Sig S_LOCATION{"SessionStateLocationLoad update",
                              "41 57 41 56 56 57 53 48 83 EC 20 48 89 D6 80 B9 28 10 00 00 00 0F 84", 0x2df5300};
const runtime::Sig S_CUTSCENE{"SessionStateCutsceneLocationLoad update",
                              "56 48 83 EC 20 48 89 D6 48 8B 81 40 10 00 00 F7 80 30 01 00 00 FD FF FF FF", 0x2daec00};
const runtime::Sig S_ON_TRACK{"SessionStateOnTrackCutsceneLocationLoad update",
                              "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC 98 03 00 00 48 89 D6 48 89 CF 0F B6 81 40 10 00 00",
                              0x2df7fb0};
// Where the LocationLoad update loads the readiness object it asks: mov rax, [rip+x].
constexpr uint64_t READINESS_LOAD = 0xe1;

std::mutex lock;

struct State {
    fs::Finish finish;
    fs::Hub hub;
    std::set<uint32_t> unnamed;
};

State &state()
{
    static State s;
    return s;
}

bool off()
{
    static const bool is = [] {
        char v[16] = {};
        DWORD n = GetEnvironmentVariableA("SWOFTY_FINISH_STALL_LOG", v, sizeof v);
        return n && n < sizeof v && (!std::strcmp(v, "0") || !std::strcmp(v, "off"));
    }();
    return is;
}

bool read_game(uint64_t at, void *out, size_t n)
{
    if (!at || at + n < at || !mem::readable(uintptr_t(at), n))
        return false;
    std::memcpy(out, reinterpret_cast<const void *>(uintptr_t(at)), n);
    return true;
}

uint64_t vtable_of(uint64_t object)
{
    uint64_t v = 0;
    return read_game(object, &v, sizeof v) ? v : 0;
}

std::string readiness(uint64_t update, uint64_t image)
{
    uint8_t code[7] = {};
    int32_t rel = 0;
    if (!read_game(update + READINESS_LOAD, code, sizeof code) || code[0] != 0x48 || code[1] != 0x8b || code[2] != 0x05)
        return {};
    std::memcpy(&rel, code + 3, sizeof rel);
    const uint64_t object = update + READINESS_LOAD + sizeof code + int64_t(rel);
    return "; readiness object rva " + fs::rva_text(object, image) + " vtable rva " + fs::rva_text(vtable_of(object), image);
}

void report(const char *tag, const fs::Flow &f, uint64_t waited, const char *after, const std::string &chain)
{
    const uint64_t image = swofty::api->module_base(), vtable = vtable_of(f.object);
    uint64_t update = 0;
    read_game(vtable + fs::UPDATE_SLOT, &update, sizeof update);
    static const uint64_t location = runtime::find(S_LOCATION, "finish stall log", "finish-stall"),
                          cutscene = runtime::find(S_CUTSCENE, "finish stall log", "finish-stall"),
                          on_track = runtime::find(S_ON_TRACK, "finish stall log", "finish-stall");
    const fs::Class c = fs::class_of(vtable ? update : 0, location, cutscene, on_track);
    std::string fields = fs::fields(read_game, c, f.object);
    if (!fields.empty())
        fields = "; " + fields + readiness(location, image);
    const frontend::view::State view = frontend::view::current();
    std::string why = std::string("[") + tag + "] flow \"" + (f.name.empty() ? "none" : f.name) + "\" for " +
                      std::to_string(waited / 1000) + " s " + after + "; vtable rva " + fs::rva_text(vtable, image) +
                      (chain.empty() ? "" : "; chain " + chain) + fields + "; view flags=" + std::to_string(view.flags) +
                      " kind=" + std::to_string(view.kind);
    swofty::log("%s", why.c_str());
    static char text[8192];
    runtime::load_stall_describe(text, sizeof text);
    if (!runtime::stall_report(1, 1, why.c_str(), text))
        swofty::log("[%s] the load-stall report could not be written", tag);
}

}

namespace runtime {

void finish_stall_flag(bool out)
{
    if (off())
        return;
    std::lock_guard<std::mutex> g(lock);
    state().finish.flag(out);
}

void finish_stall_flow(uint32_t hash, uint32_t to, const char *name, uintptr_t object)
{
    if (off() || !name)
        return;
    const fs::Flow f{hash, object, name};
    bool left = false;
    if (to == 3 && f.name == "SessionStateCareerHubUpdate") {
        swofty_core::apply::moments::CareerWeekend w;
        left = swofty_core::apply::moments::career_weekend(w) && w.progress == runtime::hub_calendar::WEEKEND_IN_PROGRESS;
    }
    bool first = false;
    {
        std::lock_guard<std::mutex> g(lock);
        State &s = state();
        s.finish.flow(f, to);
        s.hub.flow(f, to);
        if (left)
            s.hub.left();
        first = name[0] == '#' && s.unnamed.insert(hash).second;
    }
    if (first)
        swofty::log("[finish-stall] flow \"%s\" vtable rva %s", name,
                    fs::rva_text(vtable_of(object), swofty::api->module_base()).c_str());
}

void finish_stall_poll(bool loading)
{
    if (off())
        return;
    const uint64_t now = GetTickCount64();
    const frontend::view::State view = frontend::view::current();
    const uint64_t frame = session_freeze::beats.frame_at.load(std::memory_order_relaxed);
    const bool counting = !loading && !frontend::view::pause_reasons() && now < frame + 2000;
    const bool scene = view.flags & (frontend::view::CUTSCENE | frontend::view::REPLAY);
    const bool driving = view.valid && !view.flags;
    fs::Flow finish, hub;
    uint64_t finish_ms = 0, hub_ms = 0;
    std::string chain;
    bool due_finish, due_hub;
    {
        std::lock_guard<std::mutex> g(lock);
        State &s = state();
        due_finish = s.finish.poll(now, counting, scene);
        if (due_finish) {
            finish = s.finish.stuck();
            finish_ms = s.finish.waited();
            chain = s.finish.chain();
        }
        due_hub = s.hub.poll(now, counting, scene || driving || loading);
        if (due_hub) {
            hub = s.hub.latest();
            hub_ms = s.hub.waited();
        }
    }
    if (due_finish)
        report("finish-stall", finish, finish_ms, "Entering after the flag", chain);
    if (due_hub)
        report("hub-stall", hub, hub_ms, "entered last since the hub closed", {});
}

}
