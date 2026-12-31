// The Win32 side of the write queue (core/runtime/write_behind.hpp): the check for a thread that must not wait, which
// reads the loader lock's owner out of the process block, so a wrong offset would have DllMain wait for a thread that
// cannot start; the append; and what handing a write to a writer thread costs. The DLL it loads is
// write_behind_dll.cpp. test/run_write_behind_test.sh builds and runs it.
#include "core/runtime/write_behind.hpp"

#include <cstdio>
#include <string>

namespace wb = runtime::write_behind;
namespace wq = runtime::write_queue;

static int failed;
static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    failed += !ok;
}

template <class F> static double us_each(int rounds, F f)
{
    LARGE_INTEGER freq, a, b;
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&a);
    for (int i = 0; i < rounds; i++)
        f();
    QueryPerformanceCounter(&b);
    return double(b.QuadPart - a.QuadPart) * 1e6 / double(freq.QuadPart) / rounds;
}

int main()
{
    HMODULE dll = LoadLibraryW(L"write_behind_dll.dll");
    auto in_dllmain = dll ? reinterpret_cast<int (*)()>(reinterpret_cast<void *>(GetProcAddress(dll, "in_dllmain"))) : nullptr;
    expect(in_dllmain != nullptr, "the test DLL loads");
    expect(in_dllmain && in_dllmain() == 1, "inside DllMain the thread must not wait");
    expect(!wb::cannot_wait(), "outside it may");

    wchar_t dir[MAX_PATH];
    GetTempPathW(MAX_PATH, dir);
    std::wstring file = std::wstring(dir) + L"swofty-write-behind-test.bin";
    DeleteFileW(file.c_str());
    bool wrote = wb::append_to(file, "one,") && wb::append_to(file, "two");
    auto size = wb::size_on_disk(file);
    expect(wrote && size && *size == 7, "appends land at the end of the file");

    auto data = std::make_shared<const std::string>(1024, 'x');
    auto job = [&] { return wb::write_whole(file, *data) ? wq::Result{} : wq::Result{3, "write failed", false}; };
    double direct = us_each(200, [&] { job(); });
    double handed = us_each(200, [&] { wb::queue().submit("test", {{file, wq::Kind::replace, data, {}}}, job); });
    std::printf("write of 1 KiB: %.1f us on the caller, %.1f us through a writer thread\n", direct, handed);
    double nothing =
        us_each(2000, [&] { wb::queue().submit("test", {{file, wq::Kind::replace, data, {}}}, [] { return wq::Result{}; }); });
    std::printf("hand-over alone: %.1f us\n", nothing);
    DeleteFileW(file.c_str());

    std::printf(failed ? "%d check(s) failed\n" : "all write_behind checks passed\n", failed);
    return failed ? 1 : 0;
}
