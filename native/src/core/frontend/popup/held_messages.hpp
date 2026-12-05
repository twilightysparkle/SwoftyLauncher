#pragma once
#include <cstddef>
#include <cstdint>

// UI messages the core keeps open across frames. The game registers the address of the handle a message is built
// into (the message's +0x90 list), and Game_UiMessage_Destroy zeroes msg in every registered handle when the message
// goes. A copy of a handle is not registered, so it keeps the instance pointer after the message is destroyed. So a
// held handle stays where it was built: hold() builds into a fixed slot and hands out a token (0 when the game built
// nothing). A slot counts as live only while msg is set and the message still lists the slot (alive); close() closes
// and unregisters only a live message and otherwise just forgets the slot.

namespace frontend::popup {

template <class H, size_t N> struct HeldMessages {
    H slots[N]{};
    bool used[N]{};

    template <class Make> uint32_t hold(Make &&make)
    {
        for (size_t i = 0; i < N; i++) {
            if (used[i])
                continue;
            slots[i] = H{};
            make(&slots[i]);
            if (!slots[i].msg) {
                slots[i] = H{};
                return 0;
            }
            used[i] = true;
            return uint32_t(i + 1);
        }
        return 0;
    }

    H *slot(uint32_t token) { return token && token <= N && used[token - 1] ? &slots[token - 1] : nullptr; }

    template <class Alive> bool live(uint32_t token, Alive &&alive)
    {
        H *h = slot(token);
        return h && h->msg && alive(h);
    }

    template <class Alive, class Close, class Release>
    bool close(uint32_t token, Alive &&alive, Close &&close_fn, Release &&release_fn)
    {
        H *h = slot(token);
        if (!h)
            return false;
        bool closed = h->msg && alive(h);
        if (closed) {
            close_fn(h);
            release_fn(h);
        }
        slots[token - 1] = H{};
        used[token - 1] = false;
        return closed;
    }

    size_t held() const
    {
        size_t n = 0;
        for (bool u : used)
            n += u;
        return n;
    }
};

}
