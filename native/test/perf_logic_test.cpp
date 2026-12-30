// Host-native unit test for the [perf] lines of the core's profiler (native/src/core/diagnostics/perf_logic.hpp): the
// profiler's state at attach, slow calls, hitches, the minute frames line, the VirtualQuery line, the process CPU line
// and the busiest probes with their call rates. Built and run by
// native/test/run_tests.sh perf_logic.

#include "core/diagnostics/perf_logic.hpp"
#include "core/diagnostics/perf/memory_logic.hpp"

#include <cstdio>
#include <string>

namespace lg = perf::logic;
namespace mem = perf::memory;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

#define CHECK_EQ(a, b)                                                                                                           \
    do {                                                                                                                         \
        std::string x_ = (a), y_ = (b);                                                                                          \
        if (x_ != y_) {                                                                                                          \
            std::printf("FAIL %s:%d\n  got:  %s\n  want: %s\n", __FILE__, __LINE__, x_.c_str(), y_.c_str());                     \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

static void grouped()
{
    CHECK_EQ(lg::grouped(0), "0");
    CHECK_EQ(lg::grouped(999), "999");
    CHECK_EQ(lg::grouped(1000), "1,000");
    CHECK_EQ(lg::grouped(18402), "18,402");
    CHECK_EQ(lg::grouped(1234567890), "1,234,567,890");
}

static void deltas()
{
    CHECK(lg::delta(10, 4) == 6);
    CHECK(lg::delta(4, 10) == 0);
    CHECK(lg::cores(60ull * 10000000, 60) == 1.0);
    CHECK(lg::cores(5, 0) == 0);
    CHECK_EQ(lg::rva_label("core", 0x1a2b3c), "core+0x1a2b3c");
}

static void vq_line()
{
    lg::VqMinute m;
    m.secs = 60;
    m.calls = 18402;
    m.ms = 912.44;
    m.worst_ms = 12.345;
    m.game_calls = 12000;
    m.game_ms = 640.06;
    m.modules = {{"progressive.dll", 3402, 112.2}, {"core", 15000, 800.24}, {"other", 0, 0}};
    m.sites = {{"core+0x2200", 4000, 100.0}, {"core+0x1a2b3c", 9100, 500.3}, {"core+0x10", 1, 0.01},
               {"core+0x20", 2, 0.02},       {"core+0x30", 3, 0.03},         {"core+0x40", 4, 0.04}};
    m.exe_hooked = true;
    m.exe_calls = 120334;
    m.exe_ms = 30.05;
    m.page_resident = 52301;
    m.page_region = 3;
    CHECK_EQ(lg::vq_line(m),
             "[perf] last 60 s: VirtualQuery from swofty 18,402 calls 912.4 ms, worst 12.35 ms (game threads 12,000 "
             "calls 640.1 ms): core 15,000 calls 800.2 ms, progressive.dll 3,402 calls 112.2 ms; top sites "
             "core+0x1a2b3c 9,100 calls 500.3 ms, core+0x2200 4,000 calls 100.0 ms, core+0x40 4 calls 0.0 ms, "
             "core+0x30 3 calls 0.0 ms, core+0x20 2 calls 0.0 ms; game exe 120,334 calls 30.1 ms; memory checks: 52,301 "
             "page(s) from the working set, 3 from VirtualQuery");

    lg::VqMinute idle;
    idle.secs = 60;
    idle.modules = {{"core", 0, 0}};
    CHECK_EQ(lg::vq_line(idle), "[perf] last 60 s: VirtualQuery from swofty 0 calls 0.0 ms (game threads 0 calls 0.0 ms); memory "
                                "checks: 0 page(s) from the working set, 0 from VirtualQuery");
    lg::VqMinute quick;
    quick.secs = 60;
    quick.short_answered = 25000;
    quick.short_ms = 80.5;
    CHECK(lg::vq_line(quick).find("; short answers: 25,000 answered 80.5 ms, 0 fell back 0.0 ms") != std::string::npos);
    quick.short_not_resident = 1200;
    quick.short_too_short = 3;
    quick.fallback_ms = 2400;
    CHECK(lg::vq_line(quick).find("1,203 fell back 2400.0 ms (not resident 1,200, protection 0, too short 3, query "
                                  "failed 0)") != std::string::npos);
}

static void ranked()
{
    std::vector<lg::Count> v = {{"a", 5, 1.0}, {"b", 9, 1.0}, {"c", 0, 9.0}, {"d", 1, 2.0}};
    auto r = lg::ranked(v, 2);
    CHECK(r.size() == 2);
    CHECK(r[0].what == "d");
    CHECK(r[1].what == "b");
}

static void memory_line()
{
    lg::MemoryMinute m;
    m.secs = 60;
    m.system_known = m.process_known = true;
    m.ram_total = 32768ull << 20;
    m.ram_free = 14000ull << 20;
    m.commit_limit = 40000ull << 20;
    m.commit_free = 18000ull << 20;
    m.working_set = 6500ull << 20;
    m.private_bytes = 7200ull << 20;
    lg::GpuMinute g;
    g.known = true;
    g.local_used = 5100ull << 20;
    g.local_budget = 11000ull << 20;
    g.non_local_used = 120ull << 20;
    g.non_local_budget = 7000ull << 20;
    m.gpus = {g, lg::GpuMinute{}};
    CHECK_EQ(lg::memory_line(m),
             "[perf] last 60 s: memory: RAM 18768/32768 MiB used, commit 22000/40000 MiB used; game working set "
             "6500 MiB, private 7200 MiB; VRAM gpu 0 5100/11000 MiB local used/budget, 120/7000 MiB shared; "
             "VRAM gpu 1 unavailable");
    lg::MemoryMinute none;
    none.secs = 60;
    CHECK_EQ(lg::memory_line(none), "[perf] last 60 s: memory: system RAM unavailable; VRAM unavailable");
    lg::MemoryMinute odd;
    odd.secs = 60;
    odd.system_known = true;
    odd.ram_total = 1ull << 30;
    odd.ram_free = 2ull << 30;
    CHECK(lg::memory_line(odd).find("RAM 0/1024 MiB used") != std::string::npos);
}

static void boot_lines()
{
    CHECK_EQ(lg::driver_text((31ull << 48) | (0ull << 32) | (15ull << 16) | 4601), "31.0.15.4601");
    CHECK_EQ(
        lg::gpu_boot_line(0, "NVIDIA GeForce RTX 3060", 0x10de, 0x2504, "31.0.15.4601", 12ull << 30, 0, 16ull << 30, false),
        "[system] gpu 0: NVIDIA GeForce RTX 3060 (vendor 0x10de device 0x2504), driver 31.0.15.4601, dedicated VRAM 12288 MiB, "
        "dedicated system 0 MiB, shared system 16384 MiB");
    CHECK(lg::gpu_boot_line(1, "Basic Render", 0x1414, 0x8c, "", 0, 0, 0, true).find("driver unknown") != std::string::npos);
    CHECK_EQ(lg::ram_boot_line(32768ull << 20, 40000ull << 20),
             "[system] ram: 32768 MiB physical, 40000 MiB commit limit (RAM plus page file)");
}

static void cpu_line()
{
    lg::CpuMinute c;
    c.secs = 60;
    c.user = 1.4249;
    c.kernel = 0.61;
    c.ours_user = 0.061;
    c.ours_kernel = 0.0204;
    c.threads = 7;
    c.top = {{"core+0x5150 (tid 812)", 0.012},
             {"core+0x9a20 (tid 900, via _beginthreadex)", 0.05},
             {"progressive.dll+0x400 (tid 77)", 0.0001},
             {"core+0x6000 (tid 4)", 0.02},
             {"core+0x7000 (tid 5)", 0.001}};
    CHECK_EQ(lg::cpu_line(c), "[perf] last 60 s: process CPU user 1.42 kernel 0.61 cores; swofty threads 0.081 cores "
                              "(user 0.061 kernel 0.020) in 7 thread(s): core+0x9a20 (tid 900, via _beginthreadex) "
                              "0.050, core+0x6000 (tid 4) 0.020, core+0x5150 (tid 812) 0.012");

    lg::CpuMinute quiet;
    quiet.secs = 60;
    quiet.user = 0.5;
    quiet.top = {{"core+0x1 (tid 1)", 0.0001}};
    quiet.threads = 1;
    CHECK_EQ(lg::cpu_line(quiet), "[perf] last 60 s: process CPU user 0.50 kernel 0.00 cores; swofty threads 0.000 "
                                  "cores (user 0.000 kernel 0.000) in 1 thread(s)");
}

static void busiest()
{
    std::vector<lg::Busy> v = {{"core game log (Ne_Log_Thunk)", 23.59, 50484},
                               {"core flow tick (events, career poll)", 60.69, 3600},
                               {"swofty.progressive api storage read", 1.2, 60},
                               {"core hud present", 0.5, 10000}};
    CHECK_EQ(lg::busiest(v, 60, 3), "core flow tick (events, career poll) 1.012 ms/s 60.0 calls/s, core game log "
                                    "(Ne_Log_Thunk) 0.393 ms/s 841.4 calls/s, swofty.progressive api storage read "
                                    "0.020 ms/s 1.0 calls/s");
    CHECK_EQ(lg::busiest({}, 60, 3), "");
    CHECK_EQ(lg::busiest({{"x", 6, 6}}, 0, 3), "x 0.000 ms/s 0.0 calls/s");
}

static void event_lines()
{
    CHECK_EQ(lg::profiler_off_line(true), "[perf] profiler off (SWOFTY_PROFILE=0); frames from the game's frame index");
    CHECK_EQ(lg::profiler_off_line(false), "[perf] profiler off (SWOFTY_PROFILE=0); frames from the flow-state ticks");
    CHECK_EQ(lg::profiler_on_line(3609.6, 50, 8, true, 15),
             "[perf] profiler on:3610 MHz timestamp counter, hitches over 50 ms, slow calls over 8 ms, frames from the game's "
             "frame index (Streamline frame tokens); report in swofty\\perf.log every 15 s");
    CHECK_EQ(lg::profiler_on_line(2400, 33.3, 4, false, 15),
             "[perf] profiler on:2400 MHz timestamp counter, hitches over 33 ms, slow calls over 4 ms, frames from the "
             "flow-state ticks (no Streamline import); report in swofty\\perf.log every 15 s");
    CHECK_EQ(lg::vq_core_line(3, true),
             "[perf] VirtualQuery accounting on in core (3 import slot(s)); thread starts tracked through _beginthreadex");
    CHECK_EQ(lg::vq_core_line(1, false),
             "[perf] VirtualQuery accounting on in core (1 import slot(s)); thread starts from start addresses only");
    CHECK_EQ(lg::vq_modules_line("F1_25.exe (2), swofty_std.dll (1)"),
             "[perf] VirtualQuery accounting on in F1_25.exe (2), swofty_std.dll (1); import slot(s) in brackets");

    CHECK(lg::slow_call_logged(0) && lg::slow_call_logged(4) && !lg::slow_call_logged(5) && !lg::slow_call_logged(99));
    CHECK(lg::slow_call_logged(100) && lg::slow_call_logged(200) && !lg::slow_call_logged(201));
    CHECK_EQ(lg::slow_call_line("core", "flow tick (events, career poll)", 12.34, false, 4120, "main menu", 0),
             "[perf] slow call: core flow tick (events, career poll) took 12.3 ms on thread 4120 during \"main menu\"");
    CHECK_EQ(lg::slow_call_line("swofty.progressive", "api storage read", 9, true, 77, "start", 4),
             "[perf] slow call: swofty.progressive api storage read took 9.0 ms on background thread 77 during \"start\" "
             "(further ones are logged every 100th)");

    CHECK(lg::heavy_hitch(60, 1.0) && lg::heavy_hitch(60, 6.0) && !lg::heavy_hitch(60, 0.9) && lg::heavy_hitch(5, 0.5));
    CHECK_EQ(lg::hitch_line(83.6, "session load", 0.42, ""),
             "[perf] hitch: 84 ms frame during \"session load\"; swofty 0.42 ms in it");
    CHECK_EQ(lg::hitch_line(120, "race", 7.5, "core hud present 6.10 ms, core flow tick 1.02 ms"),
             "[perf] hitch: 120 ms frame during \"race\"; swofty 7.50 ms in it (core hud present 6.10 ms, core flow tick "
             "1.02 ms)");

    lg::FrameMinute m{
        60, 3590, 16.7, 33.4, 2, 61.2, 3.456, "core flow tick (events, career poll) 1.012 ms/s 60.0 calls/s", "core hud present"};
    CHECK_EQ(lg::frame_line(m), "[perf] last 60 s: 3590 frame(s) (60 fps, p99 33.4 ms, 2 over 50 ms); swofty 1.020 ms/s on "
                                "game threads (core flow tick (events, career poll) 1.012 ms/s 60.0 calls/s); worst call "
                                "3.46 ms (core hud present)");
    CHECK_EQ(lg::frame_line(lg::FrameMinute{}),
             "[perf] last 0 s: 0 frame(s) (0 fps, p99 0.0 ms, 0 over 50 ms); swofty 0.000 ms/s on game threads; worst call "
             "0.00 ms");
    std::string long_during(3000, 'x');
    CHECK_EQ(lg::hitch_line(50, long_during, 1, ""),
             "[perf] hitch: 50 ms frame during \"" + long_during + "\"; swofty 1.00 ms in it");
}

static void slots()
{
    for (uintptr_t a : {uintptr_t(0x180001234), uintptr_t(0x7ff612345678), uintptr_t(1)})
        CHECK(lg::site_slot(a, 10) < 1024);
    CHECK(lg::site_slot(0x180001234, 10) != lg::site_slot(0x180001235, 10));
}

constexpr uint64_t MB = mem::MIB, GB = mem::GIB;

static mem::Process process(uint32_t pid, uint32_t parent, uint64_t created, uint64_t mib, const char *name)
{
    return {pid, parent, created, mib * MB, name, true};
}

static uint64_t group(const mem::Holders &h, const std::string &name)
{
    for (const mem::Group &g : h.named)
        if (g.name == name)
            return g.bytes / MB;
    return 0;
}

static void memory_groups()
{
    std::vector<mem::Process> all = {process(10, 1, 100, 160, "Swofty-Launcher.exe"),
                                     process(11, 10, 110, 90, "msedgewebview2.exe"),
                                     process(12, 11, 111, 700, "msedgewebview2.exe"),
                                     process(13, 10, 112, 40, "their-addon-helper.exe"),
                                     process(14, 10, 113, 5, "cmd.exe"),
                                     process(15, 14, 114, 300, "steam.exe"),
                                     process(16, 15, 115, 60, "private-name.exe"),
                                     process(17, 10, 50, 30, "older-than-its-parent.exe"),
                                     process(20, 2, 10, 200, "msedgewebview2.exe"),
                                     process(30, 3, 10, 1000, "chrome.exe"),
                                     process(31, 30, 11, 500, "chrome.exe"),
                                     process(40, 4, 10, 2000, "secret-tool.exe"),
                                     process(41, 40, 11, 1500, "secret-tool.exe"),
                                     process(50, 5, 10, 14000, "F1_25.exe"),
                                     process(60, 6, 10, 12, "simhubwpf.exe")};
    all.push_back({99, 0, 0, 0, "protected.exe", false});
    mem::Holders h = mem::holders(all);
    CHECK(group(h, "launcher") == 160 && group(h, "launcher web views") == 790 && group(h, "launcher helpers") == 45);
    CHECK(group(h, "Steam") == 300 && group(h, "other web views") == 200 && group(h, "Chrome") == 1500);
    CHECK(group(h, "second copy of the game") == 14000 && group(h, "simhubwpf") == 12);
    CHECK(h.unnamed == 3590 * MB && h.unnamed_count == 4 && h.largest == 3500 * MB && h.largest_count == 2);
    CHECK(h.unreadable == 1);
    mem::Totals t;
    t.commit = 40000 * MB, t.limit = 41000 * MB, t.game = 15000 * MB;
    t.paged_pool = 900 * MB, t.nonpaged_pool = 700 * MB, t.pools_known = true, t.hours_up = 366;
    std::string line = mem::holders_line("less than 2 GB free", t, int64_t(4000 * MB), h, 1.26);
    CHECK_EQ(
        line,
        "[perf] memory use, MiB (less than 2 GB free): commit 40000/41000, game 15000, outside the game 25000 (+4000 since the "
        "last such line); second copy of the game 14000, Chrome 1500 in 2, launcher web views 790 in 2, Steam 300, other web "
        "views 200, launcher 160, launcher helpers 45 in 2, smaller known programs 12, other programs 3590 in 4 (the largest "
        "3500 in 2); Windows kernel 900 paged, 700 nonpaged; Windows up 366 h; not explained 2803; 1 process(es) not "
        "readable; read in 1.3 ms");
    for (const char *name : {"secret", "private-name", "their-addon", "cmd.exe", "protected", "older-than"})
        CHECK(line.find(name) == std::string::npos);
    std::vector<mem::Process> loop = {process(1, 2, 0, 1, "a.exe"), process(2, 1, 0, 1, "b.exe"), process(3, 3, 0, 1, "c.exe")};
    CHECK(mem::holders(loop).unnamed_count == 3);
}

static void memory_launched()
{
    CHECK_EQ(mem::launched_as("helper.exe", "C:\\Users\\x\\AppData\\Roaming\\swofty\\Addons\\swofty.uniforms\\bin\\helper.exe"),
             "helper swofty.uniforms");
    CHECK_EQ(mem::launched_as("Swofty-Launcher.exe", "C:\\a\\swofty-launcher.exe"), "launcher");
    CHECK_EQ(mem::launched_as("conhost.exe", ""), "console hosts");
    std::vector<mem::Process> all(4);
    all[0].pid = 1, all[0].name = "steam.exe";
    all[1].pid = 2, all[1].parent = 1, all[1].name = "swofty.exe";
    all[2].pid = 3, all[2].parent = 2, all[2].name = "helper.exe";
    all[3].pid = 4, all[3].parent = 1, all[3].name = "other.exe";
    std::unordered_map<uint32_t, const mem::Process *> by_pid;
    for (const mem::Process &p : all)
        by_pid.emplace(p.pid, &p);
    CHECK(mem::is_launchers(all[1], by_pid) && mem::is_launchers(all[2], by_pid));
    CHECK(!mem::is_launchers(all[0], by_pid) && !mem::is_launchers(all[3], by_pid));
    CHECK(mem::launched_line(60, {}).empty());
    CHECK_EQ(mem::launched_line(60, {{"cli", 30 * MB, 1}, {"web views", 300 * MB, 11}}),
             "[perf] last 60 s: launcher processes, MiB private commit: 330 in all; web views 300 in 11, cli 30");
    std::vector<mem::Group> many(100, mem::Group{"helper swofty.an-addon-with-a-long-id", 10 * MB, 1});
    std::string cut = mem::launched_line(60, many);
    size_t named = 0;
    for (size_t at = cut.find("helper "); at != std::string::npos; at = cut.find("helper ", at + 1))
        named++;
    CHECK(cut.size() < 2000);
    CHECK(cut.find(", and " + std::to_string(100 - named) + " more not named (" + std::to_string(10 * (100 - named)) + ")") !=
          std::string::npos);
}

static void memory_watch()
{
    mem::Watch steps;
    CHECK(std::string(steps.due(34 * GB, 54 * GB, 16 * GB)) == "first minute");
    CHECK(!steps.due(36 * GB, 54 * GB, 16 * GB));
    CHECK(std::string(steps.due(38 * GB, 54 * GB, 16 * GB)) == "3 GB more outside the game" && steps.since == int64_t(4 * GB));
    CHECK(!steps.due(39 * GB, 54 * GB, 17 * GB));
    CHECK(std::string(steps.due(42 * GB, 54 * GB, 17 * GB)) == "3 GB more outside the game");
    CHECK(!steps.due(46 * GB, 54 * GB, 17 * GB));
    CHECK(std::string(steps.due(49 * GB, 54 * GB, 17 * GB)) == "less than 6 GB free");
    CHECK(std::string(steps.due(53 * GB, 54 * GB, 17 * GB)) == "less than 2 GB free");
    CHECK(steps.lines == 5 && !steps.due(60 * GB, 70 * GB, 17 * GB) && !steps.due(69 * GB, 70 * GB, 17 * GB));

    mem::Watch short_of_memory;
    const uint64_t commit[] = {33895, 34005, 34087, 35854, 37740, 39406, 40884, 42605},
                   limit[] = {35085, 37149, 37149, 38190, 38190, 40250, 41279, 42857},
                   game[] = {13282, 13412, 13431, 13575, 14951, 15200, 14722, 15232};
    std::string seen;
    for (int i = 0; i < 8; i++)
        if (short_of_memory.due(commit[i] * MB, limit[i] * MB, game[i] * MB))
            seen += std::to_string(i) + " ";
    CHECK_EQ(seen, "0 5 7 ");

    mem::Watch unknown;
    CHECK(!unknown.due(0, 0, 0) && unknown.lines == 0);
}

static void memory_warning()
{
    mem::Warning w;
    CHECK(!w.reading(0, 1 * GB) && !w.reading(5, 1 * GB) && w.reading(10, 1 * GB));
    CHECK(!w.reading(15, 1 * GB) && !w.reading(60, 5 * GB) && !w.reading(65, 1 * GB) && !w.reading(90, 1 * GB));
    CHECK(!w.reading(95, 7 * GB) && !w.reading(100, 1 * GB) && !w.reading(105, 3 * GB) && !w.reading(110, 1 * GB));
    CHECK(!w.reading(115, 1 * GB) && w.reading(120, 1 * GB) && w.count == 2);
    CHECK(!w.reading(130, 9 * GB) && !w.reading(135, 0) && !w.reading(150, 0) && w.count == 2);
    CHECK_EQ(mem::warning_line(1, 1500 * MB), "[perf] low memory: a warning would have shown now (1 of 2): 1500 MiB of commit "
                                              "free, below 2048 MiB for 10 s; nothing was shown to the player");
}

int main()
{
    grouped();
    deltas();
    vq_line();
    ranked();
    cpu_line();
    memory_line();
    boot_lines();
    busiest();
    event_lines();
    slots();
    memory_groups();
    memory_launched();
    memory_watch();
    memory_warning();
    if (g_fail) {
        std::printf("%d check(s) failed\n", g_fail);
        return 1;
    }
    std::printf("perf logic test: all checks passed\n");
    return 0;
}
