#include "core/render/postfx/callout_lock.hpp"

#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <future>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

using namespace render::postfx;

static int failures = 0;

static void check(bool ok, const std::string &what)
{
    std::printf("%s  %s\n", ok ? "ok  " : "FAIL", what.c_str());
    failures += !ok;
}

static void finishes(std::future<void> &f, const char *what)
{
    if (f.wait_for(std::chrono::seconds(10)) == std::future_status::ready)
        return;
    std::printf("FAIL  %s: the threads are deadlocked\n", what);
    std::fflush(stdout);
    std::_Exit(1);
}

int main()
{
    std::vector<int> applied;
    DeferringLock<int> lock([&](const int &v) { applied.push_back(v); });
    std::mutex addon;
    int observed = 0;
    uint64_t slow = 0;

    // One thread holds the lock and records a command the addon's observer watches, while the other holds the addon's
    // mutex and takes the lock, as an addon's call into the core does.
    {
        std::promise<void> holding, owns_addon;
        auto held = holding.get_future(), owned = owns_addon.get_future();
        auto a = std::async(std::launch::async, [&] {
            std::lock_guard<DeferringLock<int>> g(lock);
            holding.set_value();
            owned.wait();
            observer_calls.call(
                "copy",
                [&] {
                    std::lock_guard<std::mutex> m(addon);
                    observed++;
                },
                slow);
        });
        auto b = std::async(std::launch::async, [&] {
            held.wait();
            std::lock_guard<std::mutex> m(addon);
            owns_addon.set_value();
            std::lock_guard<DeferringLock<int>> g(lock);
        });
        finishes(a, "an observer under the post-processing lock");
        finishes(b, "the lock taken under the addon's mutex");
    }
    check(observed == 0, "the core's own commands under the lock reach no addon observer");

    // The thread holding the lock waits for something the other holds while it names a resource.
    {
        std::promise<void> holding, owns_addon;
        auto held = holding.get_future(), owned = owns_addon.get_future();
        auto a = std::async(std::launch::async, [&] {
            std::lock_guard<DeferringLock<int>> g(lock);
            holding.set_value();
            owned.wait();
            std::lock_guard<std::mutex> m(addon);
        });
        auto b = std::async(std::launch::async, [&] {
            held.wait();
            std::lock_guard<std::mutex> m(addon);
            owns_addon.set_value();
            lock.post(1);
        });
        finishes(a, "a lock holder waiting for the addon's mutex");
        finishes(b, "a name given under the addon's mutex");
    }
    check(applied == std::vector<int>{1}, "a name posted while the lock was held is applied by its holder");

    {
        applied.clear();
        std::lock_guard<DeferringLock<int>> outer(lock);
        auto a = std::async(std::launch::async, [&] { lock.post(5); });
        finishes(a, "a post while this thread holds the lock");
        {
            std::lock_guard<DeferringLock<int>> inner(lock);
        }
        check(applied.empty(), "nothing posted is applied inside a nested hold");
    }
    check(applied == std::vector<int>{5}, "it is applied when the outer hold ends");

    observer_calls.call("copy", [&] { observed++; }, slow);
    check(observed == 1 && !slow, "the game's commands still reach the observer");

    applied.clear();
    lock.post(2);
    check(applied == std::vector<int>{2}, "a post with the lock free is applied at once");

    {
        std::promise<void> holding, posted;
        auto held = holding.get_future(), done = posted.get_future();
        std::vector<int> while_held;
        auto a = std::async(std::launch::async, [&] {
            std::lock_guard<DeferringLock<int>> g(lock);
            holding.set_value();
            done.wait();
            while_held = applied;
        });
        held.wait();
        check(lock.owner() != 0 && lock.owner() != thread_number(), "the lock names the thread that holds it");
        lock.post(3);
        lock.post(4);
        posted.set_value();
        finishes(a, "two posts to a held lock");
        check(while_held == std::vector<int>{2}, "a post does not run under another thread's hold");
        check(applied == std::vector<int>({2, 3, 4}), "posted names keep their order");
        check(lock.owner() == 0, "a free lock has no owner");
    }

    {
        std::promise<void> inside, release;
        auto entered = inside.get_future(), go = release.get_future();
        auto a = std::async(std::launch::async, [&] {
            std::snprintf(observer_calls.addon, sizeof observer_calls.addon, "test.addon");
            observer_calls.call(
                "barrier",
                [&] {
                    inside.set_value();
                    go.wait();
                    std::this_thread::sleep_for(std::chrono::milliseconds(ObserverCalls::SLOW_MS + 100));
                },
                slow);
        });
        entered.wait();
        char text[512] = {};
        observer_calls.report(text, sizeof text, milliseconds());
        check(std::strstr(text, "barrier observer of test.addon") != nullptr, std::string("a running observer is named:") + text);
        release.set_value();
        finishes(a, "a slow observer");
        check(slow >= ObserverCalls::SLOW_MS, "the first observer call over a second is reported");
        text[0] = 0;
        observer_calls.report(text, sizeof text, milliseconds());
        check(!text[0], "a returned observer is not listed");
        observer_calls.call(
            "barrier", [] { std::this_thread::sleep_for(std::chrono::milliseconds(ObserverCalls::SLOW_MS + 100)); }, slow);
        check(!slow, "only once");
    }

    std::printf("%s\n", failures ? "FAILED" : "all callout lock checks passed");
    return failures ? 1 : 0;
}
