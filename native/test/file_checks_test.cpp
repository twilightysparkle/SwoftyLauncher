// Host unit test for core/render/postfx/file_checks_logic.hpp: the post-processing file checks run on a thread of their
// own, so a drive that hangs never holds up the render side, and postfx.off still works within two seconds.
// native/test/run_tests.sh file_checks builds and runs it.
#include "core/render/postfx/file_checks_logic.hpp"
#include "core/runtime/off_thread.hpp"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <thread>

using namespace render::postfx;

static int failed = 0;
static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

struct Disk {
    std::mutex lock;
    std::map<std::wstring, std::pair<std::string, uint64_t>> files;
    std::atomic<bool> hung{false}, stuck{false};
    std::atomic<int> calls{0};
    std::thread::id render = std::this_thread::get_id();
    std::atomic<int> on_render{0};

    void write(const std::wstring &path, const std::string &text, uint64_t at)
    {
        std::lock_guard<std::mutex> g(lock);
        files[path] = {text, at};
    }
    void drop(const std::wstring &path)
    {
        std::lock_guard<std::mutex> g(lock);
        files.erase(path);
    }
    bool has(const std::wstring &path)
    {
        std::lock_guard<std::mutex> g(lock);
        return files.count(path) != 0;
    }
    void touch()
    {
        calls++;
        on_render += std::this_thread::get_id() == render;
        while (hung) {
            stuck = true;
            std::this_thread::sleep_for(std::chrono::milliseconds(5));
        }
        stuck = false;
    }
};

struct Files {
    std::shared_ptr<Disk> disk;

    bool exists(const std::wstring &path) const
    {
        disk->touch();
        return disk->has(path);
    }
    bool mtime(const std::wstring &path, uint64_t *at) const
    {
        disk->touch();
        std::lock_guard<std::mutex> g(disk->lock);
        auto it = disk->files.find(path);
        if (it == disk->files.end())
            return false;
        *at = it->second.second;
        return true;
    }
    std::string read(const std::wstring &path, size_t limit) const
    {
        disk->touch();
        std::lock_guard<std::mutex> g(disk->lock);
        auto it = disk->files.find(path);
        return it == disk->files.end() || it->second.first.size() > limit ? std::string() : it->second.first;
    }
    void remove(const std::wstring &path) const
    {
        disk->touch();
        disk->drop(path);
    }
    bool parse(const std::string &text, std::string &out) const
    {
        if (text.empty() || text == "half")
            return false;
        out = text;
        return true;
    }
};

using Checks = FileChecks<Files, std::string>;

static std::shared_ptr<Checks> open_checks(const std::shared_ptr<Disk> &disk)
{
    auto c = std::make_shared<Checks>(Files{disk});
    c->off_file = L"off";
    c->config_file = L"active";
    c->request_file[REQ_TRACE] = L"trace";
    return c;
}

static void looks(Checks &c, unsigned n)
{
    for (unsigned i = 0; i < n; i++)
        c.look();
}

static void values()
{
    auto disk = std::make_shared<Disk>();
    disk->write(L"off", "", 1);
    auto c = open_checks(disk);
    expect(!c->off(), "nothing is off before the first look");
    c->look();
    expect(c->off(), "the first look reads the switch");
    disk->drop(L"off");
    looks(*c, Checks::SLOW);
    expect(!c->off(), "the switch goes back once its file is gone");

    std::string text;
    expect(!c->take(REQ_TRACE, text), "no request without its file");
    disk->write(L"trace", "120", 1);
    disk->write(L"clip", "9", 1);
    looks(*c, Checks::SLOW);
    expect(!disk->has(L"trace"), "a request's file is removed when it is read");
    disk->write(L"trace", "60", 2);
    looks(*c, Checks::SLOW);
    expect(disk->has(L"trace"), "a second request waits for the first to be taken");
    expect(c->take(REQ_TRACE, text) && text == "120", "a request hands over its text");
    expect(!c->take(REQ_TRACE, text), "a request is taken once");
    looks(*c, Checks::SLOW);
    expect(c->take(REQ_TRACE, text) && text == "60", "the second request follows");
    expect(!c->take(REQ_CLIP, text) && disk->has(L"clip"), "a request no one listens for is left alone");
}

static void config()
{
    auto disk = std::make_shared<Disk>();
    auto c = open_checks(disk);
    std::string next;
    c->look();
    expect(!c->take_config(next), "no config without its file");
    disk->write(L"active", "one", 10);
    c->look();
    expect(c->take_config(next) && next == "one", "a config is handed over");
    c->look();
    expect(!c->take_config(next), "an unchanged config is not handed over again");
    disk->write(L"active", "half", 11);
    c->look();
    expect(!c->take_config(next), "a config that does not parse is not handed over");
    disk->write(L"active", "two", 11);
    c->look();
    expect(c->take_config(next) && next == "two", "it is read again until it parses, at the same write time too");
}

static void hanging_drive()
{
    using Clock = std::chrono::steady_clock;
    auto ms = [](Clock::time_point t) { return std::chrono::duration<double, std::milli>(Clock::now() - t).count(); };
    auto disk = std::make_shared<Disk>();
    auto c = open_checks(disk);
    c->look();
    disk->on_render = 0;
    runtime::OffThread work([c] { c->look(); }, 250, 5000);
    std::string text, next;
    double slowest = 0;
    auto frame = [&] {
        Clock::time_point t = Clock::now();
        work.want();
        bool off = c->off();
        c->take(REQ_TRACE, text);
        c->take_config(next);
        slowest = std::max(slowest, ms(t));
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
        return off;
    };
    disk->hung = true;
    Clock::time_point start = Clock::now();
    while (ms(start) < 1500)
        frame();
    expect(disk->stuck.load(), "the drive hung in the checks' thread");
    expect(slowest < 100, "no frame waits for a drive that hangs");
    disk->hung = false;
    disk->write(L"off", "", 1);
    start = Clock::now();
    while (!frame() && ms(start) < 5000) {
    }
    expect(ms(start) < 2000, "postfx.off turns the passes off within two seconds");
    disk->drop(L"off");
    start = Clock::now();
    while (frame() && ms(start) < 5000) {
    }
    expect(ms(start) < 2000, "and back on within two seconds");
    expect(disk->on_render == 0, "the render side never touches the drive");
}

static void stops()
{
    auto disk = std::make_shared<Disk>();
    {
        auto c = open_checks(disk);
        runtime::OffThread work([c] { c->look(); }, 50, 5000);
        work.want();
        while (!work.runs())
            std::this_thread::sleep_for(std::chrono::milliseconds(1));
    }
    std::this_thread::sleep_for(std::chrono::milliseconds(300));
    const int before = disk->calls;
    std::this_thread::sleep_for(std::chrono::milliseconds(300));
    expect(disk->calls == before, "the checks stop with their owner");
}

int main()
{
    values();
    config();
    hanging_drive();
    stops();
    if (failed) {
        std::printf("%d check(s) failed\n", failed);
        return 1;
    }
    std::printf("file checks: all checks passed\n");
    return 0;
}
