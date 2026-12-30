#include "core/diagnostics/asset_loader.hpp"
#include "core/diagnostics/asset_loader_logic.hpp"
#include "core/diagnostics/boot_route.hpp"
#include "core/diagnostics/crash/stall_limit_logic.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/hashing.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <psapi.h>
#include <tlhelp32.h>

#include <swofty/mem.hpp>

#include <algorithm>
#include <atomic>
#include <cstdint>
#include <cstring>

// The load-stall report's asset loader and memory section. A signature gives the global of the game's resource module, once
// at the ready stage. Nothing is hooked and nothing is written: the report reads the loader with the core's page-table
// checked reads, and stops after the report's time limit (stall_limit). On a build whose fields are not proven the loader is not
// read. A second signature gives the global of the asset manifest, which names the archives; without it their hashes are shown.
//
// The memory line holds sums only. The other programs on the PC are the player's own business, so no name is kept or written.
// SWOFTY_MENU_SCENE_LOG=0 turns the section off, together with the main menu's scene (boot_route.cpp).

namespace {

namespace al = runtime::asset_loader;
namespace bp = runtime::build_proof;

const runtime::Sig S_MODULE{"the resource module", al::kPattern, al::kKbModule, runtime::Sig::riprel, 0, 3, 7};

const runtime::Sig S_MANIFEST{"the asset manifest", al::kManifestPattern, al::kKbManifest, runtime::Sig::riprel, 0x1a, 0x1d, 7};

constexpr bp::Proof LAYOUT{"the asset file loader's fields behind the resource module (+0x58)",
                           bp::bit(bp::Build::kb) | bp::bit(bp::Build::ea) | bp::bit(bp::Build::steam_1_0_145) |
                               bp::bit(bp::Build::ea_1_0_145)};
constexpr bp::Gate GATE{"the asset loader in the load-stall report", &LAYOUT};

constexpr size_t MAX_PROCESSES = 1024;

constinit std::atomic<bool> on{false};
constinit std::atomic<uint64_t> module_at{0}, manifest_at{0};
constinit uint64_t began = 0;
constinit bool cut = false;
constinit al::Loader loader{};
constinit al::Mark last_mark{};
constinit uint64_t last_marked = 0;
constinit al::Process processes[MAX_PROCESSES]{};

bool read_game(uint64_t at, void *out, size_t n)
{
    cut = cut || runtime::stall_limit::over(began, GetTickCount64());
    if (cut || !at || at + n < at || !swofty::mem::readable(uintptr_t(at), n))
        return false;
    std::memcpy(out, reinterpret_cast<const void *>(at), n);
    return true;
}

bool switched_on()
{
    char v[8] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_MENU_SCENE_LOG", v, sizeof v);
    return !(n && n < sizeof v && (!std::strcmp(v, "0") || !std::strcmp(v, "off")));
}

bool private_bytes(HANDLE process, uint64_t &bytes)
{
    PROCESS_MEMORY_COUNTERS_EX m{};
    m.cb = sizeof m;
    if (!GetProcessMemoryInfo(process, reinterpret_cast<PROCESS_MEMORY_COUNTERS *>(&m), sizeof m))
        return false;
    bytes = m.PrivateUsage;
    return true;
}

void launcher_memory(al::Memory &m)
{
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snap == INVALID_HANDLE_VALUE)
        return;
    size_t n = 0;
    PROCESSENTRY32W e{};
    e.dwSize = sizeof e;
    for (BOOL more = Process32FirstW(snap, &e); more && n < MAX_PROCESSES; more = Process32NextW(snap, &e)) {
        char exe[32] = {};
        for (size_t i = 0; i + 1 < sizeof exe && e.szExeFile[i]; i++)
            exe[i] = e.szExeFile[i] < 0x80 ? char(e.szExeFile[i]) : '?';
        processes[n++] = {e.th32ProcessID, e.th32ParentProcessID, al::kind_of(exe)};
    }
    CloseHandle(snap);
    al::adopt(processes, n);
    m.launcher_read = n != 0;
    for (size_t i = 0; i < n; i++) {
        if (processes[i].kind != al::Process::launcher)
            continue;
        m.processes++;
        uint64_t bytes = 0;
        HANDLE h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, processes[i].pid);
        if (h && private_bytes(h, bytes))
            m.launcher += bytes;
        else
            m.unread++;
        if (h)
            CloseHandle(h);
    }
}

al::Memory memory()
{
    al::Memory m;
    MEMORYSTATUSEX s{};
    s.dwLength = sizeof s;
    m.system = GlobalMemoryStatusEx(&s);
    m.limit = s.ullTotalPageFile;
    m.free = s.ullAvailPageFile;
    m.game_read = private_bytes(GetCurrentProcess(), m.game);
    launcher_memory(m);
    return m;
}

}

namespace runtime {

void asset_loader_setup()
{
    static bool done;
    if (done || !switched_on())
        return;
    done = true;
    if (runtime::holds(GATE)) {
        module_at.store(runtime::find(S_MODULE, "asset loader", "stall"));
        manifest_at.store(runtime::find(S_MANIFEST, "asset loader", "stall"));
    }
    on.store(true);
}

size_t asset_loader_report(char *out, size_t cap)
{
    if (!on.load())
        return 0;
    stall_order::Out o(out, cap);
    o.put("\n== Asset loader and memory (read while the game runs)\n");
    if (uint64_t at = module_at.load()) {
        began = GetTickCount64();
        cut = false;
        al::capture(read_game, at, manifest_at.load(), loader);
        if (loader.thread)
            loader.thread_id = GetThreadId(reinterpret_cast<HANDLE>(uintptr_t(loader.thread)));
        al::text(o, loader);
        const al::Mark now = al::mark(loader);
        if (al::same(now, last_mark))
            o.put("    same file and resource as %llu s ago\n", (unsigned long long)((began - last_marked + 500) / 1000));
        last_mark = now;
        last_marked = began;
        if (boot_job_running())
            al::group_text(o, read_game, at, manifest_at.load(), fnv64(al::kBootGroup), overlay_archive);
        if (cut)
            o.put("    the reading was cut after %llu ms: what is missing above was not read\n",
                  (unsigned long long)(GetTickCount64() - began));
    } else
        o.put("  asset loader: not known on this build\n");
    al::text(o, memory());
    return o.size();
}

}
