#include "loader/loader_memory.h"

#include <cstdio>
#include <string>

static int failed = 0;

static void expect(bool ok, const std::string &what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok)
        failed++;
}

static std::string line(LoaderMemory start, LoaderMemory core, LoaderMemory addons, LoaderMemory end)
{
    char out[256];
    loader_memory_line(out, sizeof out, start, core, addons, end);
    return out;
}

int main()
{
    const size_t mib = 1 << 20;
    LoaderMemory windows = loader_memory(1, 300 * mib, 500 * mib);
    expect(windows.mib == 300 && !windows.working_set, "private bytes where there are some");
    LoaderMemory proton = loader_memory(1, 0, 500 * mib);
    expect(proton.mib == 500 && proton.working_set, "the working set where Wine leaves private bytes at 0");
    expect(!loader_memory(0, 300 * mib, 500 * mib).mib && !loader_memory(1, 0, 0).mib, "nothing where neither can be read");

    std::string said =
        line(proton, loader_memory(1, 0, 510 * mib), loader_memory(1, 0, 900 * mib), loader_memory(1, 0, 905 * mib));
    expect(said.find("memory: working set 500 MiB before the addons; core +10, addons +390, mixin commit +5") == 0, said);
    said = line(windows, windows, windows, windows);
    expect(said.find("memory: private 300 MiB") == 0, said);
    said = line(windows, loader_memory(0, 0, 0), windows, windows);
    expect(said == "memory: unreadable, so what loading the addons took is not known", said);
    return failed ? 1 : 0;
}
