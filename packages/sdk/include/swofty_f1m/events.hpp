// SPDX-License-Identifier: MIT
#pragma once
#include <string>
#include <swofty_f1m/host.hpp>

// The game's events, by name (SWOFTY_F1M_EVENT_*), and the bridge to the addon's page. The first subscription to an event
// puts in what the core needs to see it.

namespace swofty::f1m {

namespace events {

inline Status drop(std::uint32_t token) { return detail::call(&SwoftyF1mHost::game, &SwoftyF1mGame::unsubscribe, token); }

// Calls fn(const json::Value &data) at each event, on the game thread. Any thread may subscribe.
template <class F> Result<Token> on(const char *event, F fn)
{
    std::uint32_t token = 0;
    auto *kept = detail::keep(std::move(fn));
    const Status s = detail::call(
        &SwoftyF1mHost::game, &SwoftyF1mGame::subscribe, event,
        +[](const char *, const char *data, void *user) { (*static_cast<F *>(user))(detail::parsed(data)); },
        static_cast<void *>(kept), &token);
    if (s)
        return Token(drop, token);
    delete kept;
    return s;
}

}

namespace bridge {

// The answer to a call from a page: ok or fail, once, from any thread. One that goes unanswered fails by itself.
class Reply {
public:
    Reply(SwoftyF1mDoneFn done, void *call) : done_(done), call_(call) {}
    Reply(Reply &&o) noexcept : done_(std::exchange(o.done_, nullptr)), call_(o.call_) {}
    Reply &operator=(Reply &&) = delete;
    ~Reply() { fail("the plugin gave no answer"); }

    void ok(const json::Value &result = {}) { send({SWOFTY_F1M_OK, ""}, json::dump(result)); }
    void fail(const std::string &reason) { send({SWOFTY_F1M_FAILED, reason.c_str()}, {}); }

private:
    void send(SwoftyF1mStatus status, const std::string &result)
    {
        if (auto done = std::exchange(done_, nullptr))
            done(status, result.data(), result.size(), call_);
    }

    SwoftyF1mDoneFn done_;
    void *call_;
};

// Answers std.native.call("plugin:<name>", method, args) with fn(std::string_view method, const json::Value &args, Reply).
// The name is the addon's id, or starts with it and a dot.
template <class F> Status serve(const std::string &name, F fn)
{
    auto *kept = detail::keep(std::move(fn));
    const Status s = detail::call(
        &SwoftyF1mHost::bridge, &SwoftyF1mBridge::serve, name.c_str(),
        +[](const char *method, const char *args, SwoftyF1mDoneFn done, void *call, void *user) {
            (*static_cast<F *>(user))(std::string_view(method ? method : ""), detail::parsed(args), Reply(done, call));
        },
        static_cast<void *>(kept));
    if (!s)
        delete kept;
    return s;
}
template <class F> Status serve(F fn) { return serve(std::string(addon()), std::move(fn)); }

// An event to every connected page: std.native.on(event).
inline Status emit(const char *event, const json::Value &data = {})
{
    return detail::call(&SwoftyF1mHost::bridge, &SwoftyF1mBridge::emit, event, json::dump(data).c_str());
}

}

}
