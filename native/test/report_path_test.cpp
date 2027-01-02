// The load-stall report runs while other threads may hold the loader, heap, log or DXGI lock for good, and must change
// nothing in the game. No function on its path may wait on an object or call the loader or DXGI, and until the file is
// written none may log or take from the heap. This reads the sources of the functions and headers named below and fails
// on a call by those names outside comments and strings, on a listed function it no longer finds, and on a report that
// does not go file, log, samples, file, log. It does not follow calls: a new function on the path has to
// be added here. It can't see inside Windows calls (the thread list and file opens may use the process heap), the game
// log's own report callbacks, or the C library's formatting. Built and run by native/test/run_tests.sh report_path.

#include <cctype>
#include <cstdio>
#include <fstream>
#include <sstream>
#include <string>
#include <vector>

static int g_fail;

static std::string slurp(const std::string &path)
{
    std::ifstream in(path);
    std::stringstream out;
    out << in.rdbuf();
    if (!in) {
        std::printf("FAIL cannot read %s\n", path.c_str());
        g_fail++;
    }
    return out.str();
}

// The source without its comments and the contents of its strings.
static std::string code_of(const std::string &text)
{
    std::string out;
    for (size_t i = 0; i < text.size(); i++) {
        const char c = text[i], next = i + 1 < text.size() ? text[i + 1] : 0;
        if (c == '/' && next == '/') {
            while (i + 1 < text.size() && text[i + 1] != '\n')
                i++;
        } else if (c == '/' && next == '*') {
            const size_t end = text.find("*/", i + 2);
            i = end == std::string::npos ? text.size() : end + 1;
        } else if (c == '"' || (c == '\'' && (i == 0 || !std::isalnum(static_cast<unsigned char>(text[i - 1]))))) {
            for (i++; i < text.size() && text[i] != c; i++)
                if (text[i] == '\\')
                    i++;
            out += c;
            out += c;
        } else
            out += c;
    }
    return out;
}

// A member defined inside its class: from `signature` to the closing brace at its line's indentation.
static std::string member(const std::string &source, const std::string &signature)
{
    const size_t at = source.find(signature);
    if (at == std::string::npos)
        return {};
    const size_t line = source.rfind('\n', at) + 1;
    const std::string close = "\n" + source.substr(line, source.find_first_not_of(' ', line) - line) + "}\n";
    const size_t end = source.find(close, at);
    return end == std::string::npos ? std::string() : source.substr(line, end - line);
}

// The definition of `name`: from its line, which starts with a type, to the closing brace in the same column.
static std::string body(const std::string &source, const std::string &name)
{
    for (size_t at = source.find(name + "("); at != std::string::npos; at = source.find(name + "(", at + 1)) {
        const size_t line = source.rfind('\n', at) + 1;
        const size_t open = source.find_first_of("{;", at);
        const bool whole = at == 0 || (!std::isalnum(static_cast<unsigned char>(source[at - 1])) && source[at - 1] != '_');
        if (!whole || source[line] == ' ' || open == std::string::npos || source[open] != '{')
            continue;
        const size_t end = source.find("\n}\n", open);
        if (end != std::string::npos)
            return source.substr(line, end - line);
    }
    return {};
}

static void check(const std::string &what, const std::string &text, bool before_the_file = true)
{
    static const char *const waits[] = {"WaitFor",          "Wait(",          "LoadLibrary", "GetProcAddress",
                                        "GetModuleHandleW", "CreateDXGI",     "QueryVideo",  "sysmem::sample",
                                        "walk_adapters",    "lock_guard<std", "scoped_lock"};
    static const char *const takes[] = {"swofty::log",
                                        " cl(",
                                        "std::string",
                                        "std::wstring",
                                        "std::vector",
                                        "std::to_",
                                        "std::make_",
                                        "malloc",
                                        "HeapAlloc",
                                        "LocalFree",
                                        "narrow(",
                                        "graphics_heap_poll",
                                        "GetThreadDescription(",
                                        "data_folder()"};
    if (text.empty()) {
        std::printf("FAIL %s not found\n", what.c_str());
        g_fail++;
        return;
    }
    const std::string code = code_of(text);
    for (size_t at = code.find("unique_lock"); at != std::string::npos; at = code.find("unique_lock", at + 1))
        if (code.substr(at, code.find(';', at) - at).find("try_to_lock") == std::string::npos) {
            std::printf("FAIL %s takes a unique_lock that waits\n", what.c_str());
            g_fail++;
        }
    auto ban = [&](const char *word) {
        if (code.find(word) != std::string::npos) {
            std::printf("FAIL %s uses %s\n", what.c_str(), word);
            g_fail++;
        }
    };
    for (const char *word : waits)
        ban(word);
    if (before_the_file)
        for (const char *word : takes)
            ban(word);
}

int main(int argc, char **argv)
{
    const std::string core = argc > 1 ? argv[1] : "../src/core";
    const std::string diagnostics = core + "/diagnostics/";
    const struct {
        const char *file;
        std::vector<const char *> functions;
    } parts[] = {
        {"team_hq.cpp",
         {"team_hq_report", "try_missing_now", "read_game", "scene_name", "game_log_text", "memory_now", "event_state"}},
        {"cutscene_wait.cpp", {"cutscene_sets_report", "state_of"}},
        {"cutscene_wait_logic.hpp", {"state_into", "waited_line"}},
        {"crash/stall_report.cpp",
         {"thread_name", "wait_kind", "stall_sample", "stall_threads_text", "stall_running_text", "stall_wheel_text",
          "present_part", "stall_present_text", "stall_camera_text", "stall_core_text", "read_section", "stall_locks_text",
          "stall_trail_text", "stall_samples_text", "sample_thread", "sample_text", "create_stall"}},
        {"crash/report_writer.cpp", {"local_stamp"}},
        {"crash/report_text_logic.hpp", {"each_line"}},
        {"loader_lock_watch.cpp", {"loader_lock_owner"}},
        {"crash/stall_frames.cpp", {"stall_lookup", "stall_tables", "export_near", "export_of", "stall_frame"}},
        {"crash/symbolizer.cpp", {"where_into", "ModuleMap::snapshot"}},
        {"crash/crash_dir.hpp", {"to_state"}},
        {"session_loader.cpp", {"session_loader_report", "session_load_summary"}},
        {"boot_route.cpp", {"boot_job_running", "boot_route_report"}},
        {"graphics_heap.cpp", {"graphics_heap_report"}},
        {"asset_loader.cpp", {"asset_loader_report", "memory", "launcher_memory"}},
        {"../render/d3d12/fence_trace.cpp", {"fence_report"}},
        {"perf/sysmem.cpp", {"last_video"}},
        {"../render/postfx.cpp", {"core_locks_report"}},
        {"../runtime/loader/mixin_queries.cpp", {"MixinManager::code_owner_into"}},
        {"../runtime/loader/patch_set.cpp", {"PatchSet::trampoline_owner_into"}},
    };
    for (const auto &part : parts) {
        const std::string source = slurp(diagnostics + part.file);
        for (const char *name : part.functions)
            check(std::string(part.file) + " " + name, body(source, name));
    }
    check("render/postfx/callout_lock.hpp report",
          member(slurp(core + "/render/postfx/callout_lock.hpp"), "size_t report(char *out"));
    // The report itself logs once the file is written: only what is between the buffers being there (without them there
    // is no file and it says so) and the first line logged is held to the second list.
    const std::string report = body(slurp(diagnostics + "crash/stall_report.cpp"), "stall_report");
    const char *const order[] = {"modules.snapshot();",
                                 "WriteFile(f, t.b, DWORD(report_end)",
                                 "cl(\"[stall] load-stall report %d of at most %d starting",
                                 "report_text::each_line(t.b, log_line)",
                                 "stall_samples_text(n)",
                                 "WriteFile(f, t.b + report_end",
                                 "report_text::each_line(t.b + report_end, log_line)",
                                 "fences::fence_report(",
                                 "WriteFile(f, t.b + fences_at",
                                 "report_text::each_line(t.b + fences_at, log_line)"};
    for (size_t i = 0, at = 0; i < sizeof order / sizeof *order; i++) {
        at = report.find(order[i], at);
        if (at == std::string::npos) {
            std::printf("FAIL stall_report: %s is missing or out of order\n", order[i]);
            g_fail++;
            break;
        }
    }
    check("stall_report", report, false);
    const size_t from = report.find(order[0]), logged = report.find(order[2]);
    check("stall_report before the file is written",
          from == std::string::npos || logged == std::string::npos ? std::string() : report.substr(from, logged - from));
    for (const char *file : {"team_hq_logic.hpp",           "team_hq_parts_logic.hpp",
                             "team_hq_cars_logic.hpp",      "team_hq_waiting_logic.hpp",
                             "scene_change_logic.hpp",      "load_stall_logic.hpp",
                             "session_load_logic.hpp",      "session_loader_logic.hpp",
                             "unload_unstick_logic.hpp",    "boot_route_logic.hpp",
                             "driver_freeze_logic.hpp",     "menu_scene_logic.hpp",
                             "asset_loader_logic.hpp",      "graphics_heap_logic.hpp",
                             "crash/stall_limit_logic.hpp", "crash/stall_locks_logic.hpp",
                             "crash/stall_order_logic.hpp", "crash/stall_present_logic.hpp",
                             "crash/stall_spin_logic.hpp",  "crash/stall_wheel_logic.hpp",
                             "crash/stall_walk.cpp",        "../render/fence_trace_logic.hpp"})
        check(file, slurp(diagnostics + file));
    std::printf(g_fail ? "%d check(s) failed\n" : "all checks passed\n", g_fail);
    return g_fail ? 1 : 0;
}
