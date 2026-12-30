#include "core/apply/files_api.hpp"
#include "core/diagnostics/cutscene_wait_logic.hpp"
#include "core/runtime/loader/core_rank.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/guarded_copy.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <string>
#include <vector>

// Cutscene asset wait log. Cutscene scripts, the New Season Grid Reveal among them, hold their Load step until
// Game_CutsceneManager_AreAssetGroupsLoaded(manager, set) answers 1 for the set of asset groups they asked for
// (re/bindings/game). A set that never loads leaves the career in that step with nothing in the log. The hook calls the
// game's function, returns its answer unchanged, and after 60 s of "not loaded" logs the manager's record of the set
// and the path of every asset group in it (cutscene_wait_logic.hpp). The manager keeps one state for the whole set, so
// the log cannot name the group that is unfinished. A path names its team, car or driver; an add-on is named when the
// core's own file route redirects that group's archive (archives the launcher merged are not tracked by the core).
// A set that loads logs nothing.
//
// A second hook on Game_CutsceneManager_IsPreparingScenes(manager, dt, mode), which a session load's cutscene step waits
// on, returns its answer unchanged and after 60 s of "busy" names each queued scene. The names are asked of the scenes on
// the calling thread under the manager's own critical section, as the game's log lines do.
// SWOFTY_CUTSCENE_WAIT_LOG=0 turns both off.

namespace {

namespace mem = swofty::mem;
namespace cw = runtime::cutscene_wait;
namespace bp = runtime::build_proof;

constexpr const char *PREPARING = "Game_CutsceneManager_IsPreparingScenes";
constexpr bp::Proof PREPARING_LAYOUT{"the cutscene manager's scene queue (+0x0, +0x78, +0x80) and a scene's name getter (+0x28)",
                                     bp::bit(bp::Build::kb) | bp::bit(bp::Build::ea) | bp::bit(bp::Build::steam_1_0_145) |
                                         bp::bit(bp::Build::ea_1_0_145)};
constexpr const char *PREPARING_BINDINGS[] = {PREPARING};
constexpr bp::Gate PREPARING_GATE{"the cutscene scene wait log", &PREPARING_LAYOUT, PREPARING_BINDINGS};

constexpr uintptr_t NAME_CALL = 0xbf;
constexpr uintptr_t ENTRIES_BEGIN = 0xb8;
constexpr uintptr_t ENTRIES_END = 0xc0;
constexpr uintptr_t ENTRY_SIZE = 0x20;
constexpr uintptr_t ENTRY_REQUEST = 0x10;
constexpr uintptr_t ENTRY_FLAGS = 0x18;
constexpr uintptr_t ENTRY_REFS = 0x1c;
constexpr uintptr_t REQUEST_JOB = 0x10;
constexpr uintptr_t JOB_STATE = 0x20;
constexpr uintptr_t SET_BEGIN = 0x8;
constexpr uintptr_t SET_END = 0x10;
constexpr size_t ENTRIES_READ = 256;

const runtime::Sig S_LOADED{"Game_CutsceneManager_AreAssetGroupsLoaded",
                            "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC 48 01 00 00 48 89 D7 48 89 CE 48 8B 09", 0x22a110};

// The game's asset group name builder, as the hooked function calls it: it fills a fixed-capacity string.
struct Name {
    void *vtable;
    uint64_t capacity;
    const char *text;
    char room[0x108];
};
using NameFn = void (*)(Name *, uint64_t);

safetyhook::InlineHook hook, preparing_hook;
cw::Tracker preparing_tracker;
cw::Scenes scenes;
NameFn name_of = nullptr;
std::mutex lock;
cw::Tracker tracker;
bool name_sets = true;

// A checked copy: the load-stall report reads the set's state from its own thread.
template <class T> bool read_copy(uintptr_t at, T &out) { return at && runtime::guarded_copy(at, out); }

cw::State state_of(uintptr_t manager, uintptr_t set)
{
    cw::State s;
    uint64_t begin = 0, end = 0;
    if (!read_copy(manager + ENTRIES_BEGIN, begin) || !read_copy(manager + ENTRIES_END, end) || end < begin)
        return s;
    for (size_t i = 0; i < ENTRIES_READ && begin + i * ENTRY_SIZE < end; i++) {
        uintptr_t entry = uintptr_t(begin + i * ENTRY_SIZE);
        uint64_t held = 0, request = 0, job = 0;
        uint8_t flags[4] = {};
        if (!read_copy(entry, held) || held != set)
            continue;
        if (!read_copy(entry + ENTRY_FLAGS, flags) || !read_copy(entry + ENTRY_REFS, s.references))
            return s;
        s.tracked = true;
        s.loading = flags[0];
        s.loaded = flags[1];
        s.unloading = flags[2];
        s.unloaded = flags[3];
        uint8_t done = 0;
        if (read_copy(entry + ENTRY_REQUEST, request) && request && read_copy(uintptr_t(request) + REQUEST_JOB, job) && job &&
            read_copy(uintptr_t(job) + JOB_STATE, done))
            s.request = done;
        return s;
    }
    return s;
}

std::string group_path(uint64_t record)
{
    uint64_t id = 0;
    if (!name_of || !mem::read(uintptr_t(record), id))
        return {};
    Name name{};
    name_of(&name, id);
    return name.text ? std::string(name.text, strnlen(name.text, sizeof name.room)) : std::string();
}

// The set's first paths, read on the game's thread as report() reads them, for a later load-stall report.
void name_set(uintptr_t set)
{
    uint64_t begin = 0, end = 0;
    size_t count = 0;
    if (mem::read(set + SET_BEGIN, begin) && mem::read(set + SET_END, end) && end >= begin)
        count = size_t((end - begin) / sizeof(uint64_t));
    std::string names;
    for (size_t i = 0; i < count && i < cw::kNamed; i++) {
        uint64_t record = 0;
        std::string path;
        if (mem::read(uintptr_t(begin + i * sizeof(uint64_t)), record))
            path = group_path(record);
        names += (i ? ", " : "") + (path.empty() ? std::string("(unreadable)") : path);
    }
    if (names.empty())
        names = "(no group readable)";
    std::lock_guard<std::mutex> hold(lock);
    tracker.name(set, count, names);
}

void report(uintptr_t manager, uintptr_t set)
{
    uint64_t begin = 0, end = 0;
    size_t count = 0;
    if (mem::read(set + SET_BEGIN, begin) && mem::read(set + SET_END, end) && end >= begin)
        count = size_t((end - begin) / sizeof(uint64_t));
    swofty::log("%s", cw::head_line(state_of(manager, set), count).c_str());
    for (size_t i = 0; i < count && i < cw::kGroups; i++) {
        uint64_t record = 0;
        std::string path, addon;
        if (mem::read(uintptr_t(begin + i * sizeof(uint64_t)), record))
            path = group_path(record);
        std::string archive = cw::archive_of(path);
        if (!archive.empty())
            addon = swofty_core::apply::files::winner(archive);
        swofty::log("%s", cw::group_line(i, path, addon).c_str());
    }
    if (count > cw::kGroups)
        swofty::log("[cutscene-wait]   and %zu more", count - cw::kGroups);
}

uint64_t loaded_hook(void *manager, const uint64_t *set_ref)
{
    uint64_t answer = hook.call<uint64_t>(manager, set_ref);
    uint64_t set = 0;
    if (!mem::read(reinterpret_cast<uintptr_t>(set_ref), set) || !set)
        return answer;
    bool due, unnamed;
    {
        std::lock_guard<std::mutex> hold(lock);
        const uint64_t now = GetTickCount64();
        due = tracker.poll(uintptr_t(set), (answer & 0xff) != 0, now, reinterpret_cast<uintptr_t>(manager));
        unnamed = name_sets && tracker.wants_name(uintptr_t(set), now);
    }
    if (unnamed)
        name_set(uintptr_t(set));
    if (due)
        report(reinterpret_cast<uintptr_t>(manager), uintptr_t(set));
    return answer;
}

bool read_guarded(uint64_t at, void *out, size_t n)
{
    if (!at || at + n < at || !mem::readable(uintptr_t(at), n))
        return false;
    std::memcpy(out, reinterpret_cast<const void *>(uintptr_t(at)), n);
    return true;
}

bool game_code(uint64_t at)
{
    MEMORY_BASIC_INFORMATION info{};
    return at && VirtualQuery(reinterpret_cast<const void *>(uintptr_t(at)), &info, sizeof info) &&
           info.AllocationBase == GetModuleHandleA(nullptr) &&
           (info.Protect & (PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY));
}

void report_scenes(uintptr_t manager, uint32_t mode)
{
    uint64_t section = 0;
    if (!read_guarded(manager + cw::kScenesLock, &section, sizeof section) ||
        !mem::readable(uintptr_t(section), sizeof(CRITICAL_SECTION)))
        section = 0;
    CRITICAL_SECTION *cs = reinterpret_cast<CRITICAL_SECTION *>(uintptr_t(section));
    if (!cs || !TryEnterCriticalSection(cs)) {
        swofty::log("[cutscene-wait] the cutscene manager has been preparing scenes for %llu s (mode %u); its scene list "
                    "could not be locked",
                    (unsigned long long)(cw::kWaitMs / 1000), mode);
        return;
    }
    cw::read_scenes(read_guarded, manager, scenes);
    std::vector<std::string> lines{cw::preparing_head(mode, scenes)};
    uint64_t image = uint64_t(reinterpret_cast<uintptr_t>(GetModuleHandleA(nullptr)));
    for (size_t i = 0; i < scenes.got; i++) {
        const cw::Scene &s = scenes.scene[i];
        std::string name;
        if (s.read && game_code(s.getter)) {
            auto get = reinterpret_cast<const char *(*)(void *)>(uintptr_t(s.getter));
            name = cw::scene_name(read_guarded,
                                  uint64_t(reinterpret_cast<uintptr_t>(get(reinterpret_cast<void *>(uintptr_t(s.object))))));
        }
        lines.push_back(cw::scene_line(i, s, name, image));
    }
    if (scenes.got < scenes.total)
        lines.push_back("[cutscene-wait]   and " + std::to_string(scenes.total - scenes.got) + " more");
    LeaveCriticalSection(cs);
    for (const std::string &line : lines)
        swofty::log("%s", line.c_str());
}

uint64_t preparing_busy(void *manager, float dt, uint32_t mode)
{
    uint64_t answer = preparing_hook.unsafe_call<uint64_t>(manager, dt, mode);
    bool due;
    {
        std::lock_guard<std::mutex> hold(lock);
        due = preparing_tracker.poll(reinterpret_cast<uintptr_t>(manager) + mode, (answer & 0xff) == 0, GetTickCount64());
    }
    if (due)
        report_scenes(reinterpret_cast<uintptr_t>(manager), mode);
    return answer;
}

void setup_preparing()
{
    if (!runtime::holds(PREPARING_GATE))
        return;
    uintptr_t at = swofty::api->resolve(PREPARING);
    if (!at) {
        swofty::log("[cutscene-wait] scene preparation not hooked: %s does not resolve on this build", PREPARING);
        return;
    }
    if (auto r = runtime::loader::install(preparing_hook, at, PREPARING, reinterpret_cast<void *>(&preparing_busy)); !r)
        swofty::log("[cutscene-wait] scene preparation not hooked: %s", r.why.c_str());
}

void setup()
{
    char v[16] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_CUTSCENE_WAIT_LOG", v, sizeof v);
    if (n && n < sizeof v && (!strcmp(v, "0") || !strcmp(v, "off"))) {
        swofty::log("[cutscene-wait] off (SWOFTY_CUTSCENE_WAIT_LOG=%s)", v);
        return;
    }
    n = GetEnvironmentVariableA("SWOFTY_STALL_HQ_CARS", v, sizeof v);
    name_sets = !(n && n < sizeof v && (!strcmp(v, "0") || !strcmp(v, "off")));
    setup_preparing();
    uintptr_t at = runtime::find(S_LOADED, "cutscene-wait", "cutscene-wait");
    if (!at)
        return;
    uint8_t call = 0;
    int32_t rel = 0;
    if (mem::read(at + NAME_CALL, call) && call == 0xe8 && mem::read(at + NAME_CALL + 1, rel))
        name_of = reinterpret_cast<NameFn>(at + NAME_CALL + 5 + rel);
    if (auto r = runtime::loader::install(hook, at, S_LOADED.what, reinterpret_cast<void *>(&loaded_hook)); !r)
        swofty::log("[cutscene-wait] not hooked: %s", r.why.c_str());
}

}

namespace runtime {

size_t cutscene_sets_report(char *out, size_t cap)
{
    if (!cap)
        return 0;
    size_t at = 0;
    auto put = [&](int n) {
        if (n > 0)
            at = size_t(n) < cap - at ? at + size_t(n) : cap - 1;
    };
    put(std::snprintf(out, cap, "  asset group sets cutscenes wait for, not finished:\n"));
    // A report must not wait for a game thread.
    std::unique_lock<std::mutex> hold(lock, std::try_to_lock);
    if (!hold.owns_lock() || !hook) {
        put(std::snprintf(out + at, cap - at, "    not available\n"));
        return at;
    }
    const uint64_t now = GetTickCount64();
    size_t shown = 0;
    tracker.waiting(now, [&](const cw::Waited &w) {
        const cw::State state = state_of(w.manager, w.batch);
        if (state.request != 2) {
            put(cw::waited_line(out + at, cap - at, w, state, now));
            shown++;
        }
    });
    if (!shown)
        put(std::snprintf(out + at, cap - at, "    none\n"));
    return at;
}

}

SWOFTY_CORE_RANK(cutscene_wait)

SWOFTY_ON_LOAD { runtime::when_code_ready("cutscene wait log", setup); }
