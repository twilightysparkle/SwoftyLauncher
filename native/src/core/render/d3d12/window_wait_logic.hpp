#pragma once

#include <array>
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <vector>

// Frame generation presents from its own thread. When exclusive fullscreen changes, DXGI's Present sends messages to
// the game window and returns once the window's thread has handled them. The game waits for the GPU on that same thread
// without handling messages, and the GPU can be waiting for the Present, so neither ends. While a Present on another
// thread is stuck, the window thread's wait handles the messages sent to it, apart from the ones held back below.
namespace render::window_wait {

constexpr uint32_t SIGNALLED = 0, MESSAGE = 1, TIMED_OUT = 258, FAILED = 0xffffffff, FOREVER = 0xffffffff;
constexpr uint32_t SLICE_MS = 250;
constexpr uint64_t STUCK_MS = 1000;

// The threads inside Present and when each went in. A thread with no free slot is not followed.
class Presents {
public:
    int enter(uint32_t thread, uint64_t now)
    {
        for (int i = 0; i < int(slots.size()); i++) {
            uint32_t free = 0;
            if (slots[i].thread.compare_exchange_strong(free, thread)) {
                slots[i].since.store(now);
                return i;
            }
        }
        return -1;
    }

    void leave(int slot)
    {
        if (slot < 0)
            return;
        slots[slot].since.store(0);
        slots[slot].thread.store(0);
    }

    bool stuck(uint32_t self, uint64_t now) const
    {
        for (const Slot &s : slots) {
            uint32_t thread = s.thread.load();
            uint64_t since = s.since.load();
            if (thread && thread != self && since && now >= since + STUCK_MS)
                return true;
        }
        return false;
    }

    // How long `thread` has been inside; false when it is not.
    bool inside(uint32_t thread, uint64_t now, uint64_t &ms) const
    {
        for (const Slot &s : slots) {
            uint64_t since = s.since.load();
            if (thread && s.thread.load() == thread && since) {
                ms = now > since ? now - since : 0;
                return true;
            }
        }
        return false;
    }

private:
    struct Slot {
        std::atomic<uint32_t> thread{0};
        std::atomic<uint64_t> since{0};
    };
    std::array<Slot, 4> slots{};
};

struct Message {
    uint32_t id;
    uintptr_t wide;
    intptr_t data;
};

// The messages on which the game changes its display mode, size or focus, or closes. The wait can be the one a buffer
// resize starts with: a mode change there would replace the sizes that resize has already read, and a new size would be
// lost, because the resize clears it at its end. Present needs none of these, and none carries a pointer or a reply.
constexpr bool holds(uint32_t id)
{
    switch (id) {
    case 0x0005: // WM_SIZE
    case 0x0006: // WM_ACTIVATE
    case 0x0007: // WM_SETFOCUS
    case 0x0008: // WM_KILLFOCUS
    case 0x0010: // WM_CLOSE
    case 0x0018: // WM_SHOWWINDOW
    case 0x0112: // WM_SYSCOMMAND
        return true;
    }
    return false;
}

// Messages held back during a wait, for the window's own message loop to handle in order. A replay message asks for
// that. While some are left, later ones queue behind them. The window's thread only.
class Held {
public:
    // Runs `work` as part of a wait. A wait inside a handler leaves the outer one in place.
    template <class Work> void during(Work work)
    {
        bool outer = waiting;
        waiting = true;
        work();
        waiting = outer;
    }

    bool keep(const Message &m)
    {
        if (!holds(m.id) || (!waiting && (running || list.empty())))
            return false;
        list.push_back(m);
        return true;
    }

    // Asks for a replay with `post` when messages are held and no replay message is on its way. Not during a wait: a
    // handler's own message loop would take each one at once.
    template <class Post> void ask(Post post)
    {
        if (!waiting && !running && !asked && !list.empty())
            asked = post();
    }

    // The replay message arrived. `handle` returns false once the window is gone; what is left goes with it.
    template <class Handle> void replay(Handle handle)
    {
        asked = false;
        if (waiting || running)
            return;
        running = true;
        for (size_t i = 0; i < list.size(); i++) {
            Message m = list[i];
            if (!handle(m))
                break;
        }
        list.clear();
        running = false;
    }

    size_t size() const { return list.size(); }

private:
    bool waiting = false, running = false, asked = false;
    std::vector<Message> list;
};

// A wait without a time limit on the window's thread. `os` waits for the object, waits for it or a sent message,
// handles sent messages, and says whether another thread's Present is stuck.
template <class Os> uint32_t wait(Os &os)
{
    for (;;) {
        uint32_t r = os.wait(SLICE_MS);
        if (r != TIMED_OUT)
            return r;
        while (os.present_stuck()) {
            r = os.wait_or_message(SLICE_MS);
            if (r == MESSAGE)
                os.handle_sent();
            else if (r == FAILED)
                return os.wait(FOREVER);
            else if (r != TIMED_OUT)
                return r;
        }
    }
}

enum class State { NONE, ARMED, SEVERAL, REFUSED };

// `slots` counts the slots taken when armed, else the ones found.
struct Armed {
    State state = State::NONE;
    bool by_value = false;
    int slots = 0;
};

// Takes the slots the import table names. Only when it names none are they looked for by the address they hold, and then
// only a single one is taken: with several, one could be data that is not the game's import.
template <class Os> Armed take_slots(Os &os)
{
    int seen = 0, taken = 0;
    os.imports([&](const typename Os::Slot &s) {
        seen++;
        taken += os.take(s);
    });
    if (seen)
        return {taken ? State::ARMED : State::REFUSED, false, taken ? taken : seen};
    typename Os::Slot only{};
    os.values([&](const typename Os::Slot &s) {
        if (!seen++)
            only = s;
    });
    if (seen != 1)
        return {seen ? State::SEVERAL : State::NONE, true, seen};
    return {os.take(only) ? State::ARMED : State::REFUSED, true, 1};
}

}
