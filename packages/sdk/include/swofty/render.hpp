// SPDX-License-Identifier: MIT
#pragma once
#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#endif
#include <atomic>
#include <cstdint>
#include <cstring>
#include <string>
#include <string_view>

#include <swofty_api.h>

// Videos the launcher renders from a web page your addon ships (docs: reference/std/render). request() asks for one
// and returns its job id; state() says how far it is; once it is done, play job.pack with the overlay's
// open_sequence. The launcher renders only while the player is not driving, and keeps the finished pack, so the same
// request later costs nothing. request() and state() may read and write files: call them outside paint callbacks,
// about once a second.
//
// Feature detection: the table is read only when the running swofty_core.dll exports SwoftyCoreRender, so an addon
// built against this header also loads on an older core and sees available() == false.

namespace swofty::render {

enum class State { queued, rendering, done, failed, unavailable };

struct Job {
    State state = State::queued;
    uint32_t frame = 0, frames = 0;
    std::string pack, error;
};

namespace detail {

inline std::atomic<const SwoftyRender *> &override_table()
{
    static std::atomic<const SwoftyRender *> t{nullptr};
    return t;
}

inline void set_table(const SwoftyRender *t) { override_table().store(t, std::memory_order_release); }

inline const SwoftyRender *table()
{
    if (auto *t = override_table().load(std::memory_order_acquire))
        return t->version >= 1 && t->size >= sizeof(SwoftyRender) ? t : nullptr;
#if defined(_WIN32)
    static std::atomic<const SwoftyRender *> found{nullptr};
    static std::atomic<bool> looked{false};
    if (looked.load(std::memory_order_acquire))
        return found.load(std::memory_order_acquire);
    HMODULE core = GetModuleHandleW(L"swofty_core.dll");
    if (!core)
        return nullptr;
    auto get = reinterpret_cast<SwoftyCoreRenderFn>(reinterpret_cast<void *>(GetProcAddress(core, "SwoftyCoreRender")));
    const SwoftyRender *t = get ? get() : nullptr;
    if (t && (t->version < 1 || t->size < sizeof(SwoftyRender)))
        t = nullptr;
    found.store(t, std::memory_order_release);
    looked.store(true, std::memory_order_release);
    return t;
#else
    return nullptr;
#endif
}

inline State state_of(uint32_t s)
{
    return s == SWOFTY_RENDER_RENDERING     ? State::rendering
           : s == SWOFTY_RENDER_DONE        ? State::done
           : s == SWOFTY_RENDER_FAILED      ? State::failed
           : s == SWOFTY_RENDER_UNAVAILABLE ? State::unavailable
                                            : State::queued;
}

}

// The core has the render table, the overlay feature and sequences are on and the game has the launcher's data folder.
inline bool available()
{
    auto t = detail::table();
    return t && t->available();
}

// Asks the launcher to render page (relative to your addon's folder, '/'-separated) with input_json, the JSON its
// prepare() gets. Returns the job id, or "" when refused (the reason is in swofty/loader.log under [render]). Keep
// calling it while you want the video: it answers from memory, and keeps the pack in the launcher's cache. A failed
// job stays failed for the launch; cancel() it and request again to try again.
inline std::string request(std::string_view page, std::string_view input_json)
{
    auto t = detail::table();
    if (!t)
        return {};
    char job[33] = {};
    int r = t->request(SwoftyText{page.data(), page.size()}, SwoftyText{input_json.data(), input_json.size()}, job, sizeof job);
    return r == SWOFTY_ASSET_OK ? std::string(job) : std::string();
}

// Fills out for one of your jobs. False for an unknown job (never requested, or cancelled) or without the table.
inline bool state(std::string_view job, Job &out)
{
    auto t = detail::table();
    if (!t)
        return false;
    SwoftyRenderState s;
    std::memset(&s, 0, sizeof s);
    s.size = sizeof s;
    if (t->state(std::string(job).c_str(), &s) != SWOFTY_ASSET_OK)
        return false;
    s.pack[sizeof s.pack - 1] = 0;
    s.error[sizeof s.error - 1] = 0;
    out.state = detail::state_of(s.state);
    out.frame = s.frame;
    out.frames = s.frames;
    out.pack = s.pack;
    out.error = s.error;
    return true;
}

// Deletes the job file and the launcher's state for it, which stops the job; request it again to start it afresh. The
// pack of a finished job stays in the launcher's cache until it is evicted.
inline void cancel(std::string_view job)
{
    if (auto t = detail::table())
        t->cancel(std::string(job).c_str());
}

}
