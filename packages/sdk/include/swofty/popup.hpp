// SPDX-License-Identifier: MIT
#pragma once
#include <string>
#include <string_view>
#include <swofty/mixin.hpp>
#ifdef _WIN32
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#endif

// The game's own message popup with your text: a title, a body and one OK button, drawn by the same
// persistent popup the game uses for its errors and confirmations. show() queues the popup from
// any thread; the core shows it on the game's flow thread, on top of the current screen.

namespace swofty::popup {

enum class Result { ok, late, unavailable, invalid };

namespace detail {

inline const SwoftyPopup *table()
{
    return api && api->version >= 7 ? api->popup : nullptr;
}

inline Result result(int r)
{
    return r == SWOFTY_ASSET_OK ? Result::ok
           : r == SWOFTY_ASSET_LATE ? Result::late
           : r == SWOFTY_ASSET_UNAVAILABLE ? Result::unavailable
                                           : Result::invalid;
}

}

// The popup library is usable: the core found the game's message system on this build.
inline bool available()
{
    auto t = detail::table();
    return t && t->available();
}

// Queue a popup. ok once queued; invalid for an empty title and body; unavailable on an older core
// or a build where the message system did not resolve. UTF-8, line breaks as '\n'.
inline Result show(std::string_view title, std::string_view body)
{
    auto t = detail::table();
    if (!t)
        return Result::unavailable;
    return detail::result(t->show(std::string(title).c_str(), std::string(body).c_str()));
}

inline const char *name(Result r)
{
    return r == Result::ok ? "ok" : r == Result::late ? "late" : r == Result::unavailable ? "unavailable" : "invalid";
}

}

namespace swofty {

struct TextPrompt {
    std::string_view title, message, initial;
    unsigned max_chars = 64;
};

// The game's own text entry box. false when it cannot open: in a session, while another box waits or is open, on an
// older core or a build without the functions, and for the rest of the game run once the game turned out to have no
// message for the box. Otherwise callback(text, ctx) runs exactly once on the game's flow thread, with the typed UTF-8
// text, or nullptr when the player cancelled or the box was not shown or was closed.
// Copy the text before returning. The box opens when the game has focus. Never ask for a password with it.
inline bool ask_text(const TextPrompt &prompt, SwoftyTextFn callback, void *ctx = nullptr)
{
#ifdef _WIN32
    HMODULE core = GetModuleHandleW(L"swofty_core.dll");
    auto get = core ? reinterpret_cast<SwoftyCoreTextEntryFn>(
                          reinterpret_cast<void *>(GetProcAddress(core, "SwoftyCoreTextEntry")))
                    : nullptr;
    const SwoftyTextEntry *t = get ? get() : nullptr;
    if (!t || t->version < 1)
        return false;
    std::string title(prompt.title), message(prompt.message), initial(prompt.initial);
    SwoftyTextRequest r{sizeof r, title.c_str(), message.c_str(), initial.c_str(), prompt.max_chars};
    return t->ask(&r, callback, ctx) != 0;
#else
    (void)prompt, (void)callback, (void)ctx;
    return false;
#endif
}

}
