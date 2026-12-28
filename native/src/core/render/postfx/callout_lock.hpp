#pragma once

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <deque>
#include <functional>
#include <mutex>
#include <thread>
#include <utility>

#ifdef _WIN32
#include <windows.h>
#endif

// The post-processing lock and the calls into addons' observers. An addon's observer takes the addon's own locks, and
// the addon calls drivers under them that call back into the core. So the core never calls an addon on a thread that
// holds the post-processing lock (what that thread records is the core's own, not the game's), and a hook a driver can
// call never waits for that lock: it posts its work, which whoever holds the lock applies.

namespace render::postfx {

inline thread_local unsigned lock_holds = 0;

inline uint32_t thread_number()
{
#ifdef _WIN32
    return GetCurrentThreadId();
#else
    return uint32_t(std::hash<std::thread::id>{}(std::this_thread::get_id()));
#endif
}

inline uint64_t milliseconds()
{
#ifdef _WIN32
    return GetTickCount64();
#else
    return uint64_t(
        std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count());
#endif
}

template <class Item> class DeferringLock {
public:
    explicit DeferringLock(std::function<void(const Item &)> apply) : apply(std::move(apply)) {}

    void lock()
    {
        mutex.lock();
        entered();
    }

    bool try_lock()
    {
        if (!mutex.try_lock())
            return false;
        entered();
        return true;
    }

    void unlock()
    {
        const bool outermost = depth == 1;
        left();
        mutex.unlock();
        if (outermost)
            collect();
    }

    // Never waits for the lock: applied here when it is free, else by the thread that holds it.
    void post(Item item)
    {
        {
            std::lock_guard<std::mutex> g(queue_lock);
            queue.push_back(std::move(item));
            waiting.store(true);
        }
        collect();
    }

    // Applies what was posted if the lock is free, for a path that reads what posted items change without the lock.
    void collect()
    {
        while (waiting.load()) {
            if (!mutex.try_lock())
                return;
            const bool held_already = depth != 0;
            if (!held_already) {
                entered();
                left();
            }
            mutex.unlock();
            if (held_already)
                return;
        }
    }

    // The thread holding the lock, 0 when it is free, and for how long it has held it. Takes no lock.
    uint32_t owner() const { return holder.load(); }
    uint64_t held_ms(uint64_t now) const
    {
        uint64_t from = since.load();
        return holder.load() && now > from ? now - from : 0;
    }

private:
    // Posted items are applied where the thread takes the lock and where it lets it go, never in a nested hold, whose
    // outer code may be reading what they change.
    void entered()
    {
        ++lock_holds;
        if (++depth == 1) {
            since.store(milliseconds());
            holder.store(thread_number());
            drain();
        }
    }

    void left()
    {
        if (depth == 1) {
            drain();
            holder.store(0);
        }
        --depth;
        --lock_holds;
    }

    void drain()
    {
        while (waiting.load()) {
            std::deque<Item> batch;
            {
                std::lock_guard<std::mutex> g(queue_lock);
                batch.swap(queue);
                if (batch.empty()) {
                    waiting.store(false);
                    return;
                }
            }
            for (const Item &item : batch)
                apply(item);
        }
    }

    std::function<void(const Item &)> apply;
    std::recursive_mutex mutex;
    std::mutex queue_lock;
    std::deque<Item> queue;
    std::atomic<bool> waiting{false};
    unsigned depth = 0;
    std::atomic<uint32_t> holder{0};
    std::atomic<uint64_t> since{0};
};

// The addon observer calls running now, so a stall report can name the one a thread is inside, and the first that took
// SLOW_MS or more. There is one addon list observer in a process; its addon's id is set before it can be called.
class ObserverCalls {
public:
    static constexpr uint64_t SLOW_MS = 1000;
    static constexpr int THREADS = 64;

    char addon[64] = "an unnamed addon";

    // False, without calling, on a thread that holds the post-processing lock. `slow` is how long the call took when
    // it is the first to take SLOW_MS or more, else 0.
    template <class Call> bool call(const char *kind, Call run, uint64_t &slow)
    {
        slow = 0;
        if (lock_holds)
            return false;
        Slot *slot = mine();
        const char *outer = nullptr;
        uint64_t outer_since = 0, began = milliseconds();
        if (slot) {
            outer = slot->kind.load(std::memory_order_relaxed);
            outer_since = slot->since.load(std::memory_order_relaxed);
            slot->kind.store(kind, std::memory_order_relaxed);
            slot->since.store(began, std::memory_order_release);
        }
        run();
        const uint64_t took = milliseconds() - began;
        if (slot) {
            slot->kind.store(outer, std::memory_order_relaxed);
            slot->since.store(outer_since, std::memory_order_release);
        }
        if (took >= SLOW_MS && !told.exchange(true))
            slow = took;
        return true;
    }

    // A line for each thread inside an observer. Takes no lock.
    size_t report(char *out, size_t cap, uint64_t now) const
    {
        size_t at = 0;
        for (const Slot &s : slots) {
            const uint64_t from = s.since.load(std::memory_order_acquire);
            const char *kind = s.kind.load(std::memory_order_relaxed);
            if (!from || !kind || at >= cap)
                continue;
            int n = std::snprintf(out + at, cap - at, "  thread %u is in the %s observer of %s for %llu ms\n",
                                  unsigned(s.thread.load()), kind, addon,
                                  static_cast<unsigned long long>(now > from ? now - from : 0));
            if (n > 0)
                at += std::min<size_t>(size_t(n), cap - at - 1);
        }
        return at;
    }

private:
    struct Slot {
        std::atomic<uint32_t> thread{0};
        std::atomic<uint64_t> since{0};
        std::atomic<const char *> kind{nullptr};
    };

    Slot *mine()
    {
        static thread_local int at = -1;
        if (at < 0) {
            at = next.fetch_add(1);
            if (at < THREADS)
                slots[at].thread.store(thread_number());
        }
        return at < THREADS ? &slots[at] : nullptr;
    }

    Slot slots[THREADS];
    std::atomic<int> next{0};
    std::atomic<bool> told{false};
};

inline constinit ObserverCalls observer_calls;

}
