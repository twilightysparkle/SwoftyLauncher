// SPDX-License-Identifier: MIT
#pragma once
#include <string>
#include <string_view>
#include <swofty_f1m/host.hpp>

// Hooks on the game's native functions, for what no other table covers. A target is a row of the core's
// ("game.db.get_day") or sig("48 8B ?? 05 ..."), a byte pattern that matches the start of one function. Any thread.

namespace swofty::f1m::mixin {

inline std::string sig(std::string_view pattern) { return "sig:" + std::string(pattern); }

inline Result<std::uintptr_t> resolve(const std::string &target)
{
    std::uintptr_t at = 0;
    const Status s = detail::call(&SwoftyF1mHost::mixin, &SwoftyF1mMixin::resolve, target.c_str(), &at);
    return s ? Result<std::uintptr_t>(at) : Result<std::uintptr_t>(s);
}

inline Status drop(std::uint32_t token) { return detail::call(&SwoftyF1mHost::mixin, &SwoftyF1mMixin::unwrap, token); }

// Calls handler in place of the target. It has the target's own signature and goes on through orig, which is set before
// the hook goes in and stays good. The highest priority runs first.
template <class R, class... A>
Result<Token> wrap(const std::string &target, R (*handler)(A...), R (*&orig)(A...), std::int32_t priority = 0)
{
    std::uint32_t token = 0;
    const Status s = detail::call(&SwoftyF1mHost::mixin, &SwoftyF1mMixin::wrap, target.c_str(), reinterpret_cast<void *>(handler),
                                  priority, reinterpret_cast<void **>(&orig), &token);
    return s ? Result<Token>(Token(drop, token)) : Result<Token>(s);
}

}
