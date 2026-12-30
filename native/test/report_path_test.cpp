// The load-stall report runs while other threads may hold the loader, heap or DXGI lock for good, and must change
// nothing in the game: no function on its path may wait on an object or call the loader or DXGI. This reads the sources
// and fails on any such call, and on a listed function it no longer finds. Built and run by
// native/test/run_tests.sh report_path.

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

static void check(const std::string &what, const std::string &text)
{
    static const char *const banned[] = {"WaitFor",    "Wait(",      "LoadLibrary",    "GetProcAddress", "GetModuleHandleW",
                                         "CreateDXGI", "QueryVideo", "sysmem::sample", "walk_adapters",  "lock_guard<std"};
    if (text.empty()) {
        std::printf("FAIL %s not found\n", what.c_str());
        g_fail++;
        return;
    }
    for (const char *word : banned)
        if (text.find(word) != std::string::npos) {
            std::printf("FAIL %s uses %s\n", what.c_str(), word);
            g_fail++;
        }
}

int main(int argc, char **argv)
{
    const std::string core = argc > 1 ? argv[1] : "../src/core";
    const std::string diagnostics = core + "/diagnostics/";
    const struct {
        const char *file;
        std::vector<const char *> functions;
    } parts[] = {
        {"team_hq.cpp", {"team_hq_report", "memory_now", "event_state"}},
        {"cutscene_wait.cpp", {"cutscene_sets_report", "state_of"}},
        {"crash/stall_report.cpp", {"stall_samples_text", "sample_thread", "sample_text", "stall_report"}},
        {"asset_loader.cpp", {"asset_loader_report", "memory", "launcher_memory"}},
        {"perf/sysmem.cpp", {"last_video"}},
    };
    for (const auto &part : parts) {
        const std::string source = slurp(diagnostics + part.file);
        for (const char *name : part.functions)
            check(std::string(part.file) + " " + name, body(source, name));
    }
    for (const char *file : {"team_hq_logic.hpp", "team_hq_cars_logic.hpp", "team_hq_waiting_logic.hpp", "scene_change_logic.hpp",
                             "crash/stall_spin_logic.hpp"})
        check(file, slurp(diagnostics + file));
    std::printf(g_fail ? "%d check(s) failed\n" : "all checks passed\n", g_fail);
    return g_fail ? 1 : 0;
}
