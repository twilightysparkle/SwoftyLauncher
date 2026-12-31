// SPDX-License-Identifier: MIT
#pragma once
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <optional>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>
#include <swofty/json.hpp>
#include <swofty_f1m_api.h>
#if defined(_MSC_VER) && !defined(__clang__)
#include <intrin.h>
#endif

// What every other header here stands on: the host the core hands the plugin, the answers its calls give, and the game
// itself (state, log, jobs on the game thread). SWOFTY_F1M_PLUGIN writes the plugin's two exports.

namespace swofty::f1m {

// The core's tables, from SWOFTY_F1M_PLUGIN's load on.
inline const SwoftyF1mHost *host;

enum class Code {
    ok = SWOFTY_F1M_OK,
    unavailable = SWOFTY_F1M_UNAVAILABLE,
    busy = SWOFTY_F1M_BUSY,
    refused = SWOFTY_F1M_REFUSED,
    failed = SWOFTY_F1M_FAILED,
};

// What a call answered. The reason is the core's and lives as long as the process.
struct Status {
    Code code = Code::ok;
    const char *reason = "";

    explicit operator bool() const { return code == Code::ok; }
};

// A value, or why there is none.
template <class T> struct Result {
    Status status;
    std::optional<T> value;

    Result(Status s) : status(s) {}
    Result(T v) : value(std::move(v)) {}

    explicit operator bool() const { return value.has_value(); }
    const T &operator*() const & { return *value; }
    T &operator*() & { return *value; }
    T &&operator*() && { return std::move(*value); }
    const T *operator->() const { return &*value; }
    T *operator->() { return &*value; }
    T value_or(T other) const { return value ? *value : std::move(other); }
};

namespace detail {

// The core knows a plugin by the address a call returns to, so a call must never be the last thing its caller does.
inline void stay()
{
#if defined(_MSC_VER) && !defined(__clang__)
    __nop();
#else
    __asm__ volatile("nop");
#endif
}

inline Status status(SwoftyF1mStatus s)
{
    stay();
    return {static_cast<Code>(s.code), s.reason ? s.reason : ""};
}

// Whether the core's table is there and has the entry.
template <class T, class F> bool has(const T *table, F T::*entry)
{
    if (!table)
        return false;
    const auto at = reinterpret_cast<const char *>(&(table->*entry)) - reinterpret_cast<const char *>(table);
    return static_cast<std::size_t>(at) + sizeof(F) <= table->size && table->*entry;
}

template <class T> const T *table(const T *SwoftyF1mHost::*which) { return has(host, which) ? host->*which : nullptr; }

inline Status missing() { return {Code::unavailable, "the core has no such call: Swofty Std is too old"}; }

template <class T, class F, class... A> Status call(const T *SwoftyF1mHost::*which, F T::*entry, A... a)
{
    const T *t = table(which);
    return has(t, entry) ? status((t->*entry)(a...)) : missing();
}

// A call that fills a buffer and says how much it needs.
template <class T, class F, class... A> Result<std::string> text(const T *SwoftyF1mHost::*which, F T::*entry, A... a)
{
    std::string buf(4096, '\0');
    for (int tries = 0;; tries++) {
        std::size_t len = 0;
        const Status s = call(which, entry, a..., buf.data(), buf.size(), &len);
        if (s) {
            buf.resize(len);
            return buf;
        }
        if (s.code != Code::refused || len < buf.size() || tries == 4)
            return s;
        buf.resize(len + 1);
    }
}

inline Result<json::Value> parsed(const Result<std::string> &text)
{
    if (!text)
        return text.status;
    json::Error err;
    json::Value v = json::parse(*text, &err);
    if (!err.ok())
        return Status{Code::failed, "the core's answer is not JSON"};
    return v;
}

inline json::Value parsed(const char *text) { return json::parse(text ? text : ""); }

template <class T> std::optional<T> as(const json::Value &v)
{
    if constexpr (std::is_same_v<T, json::Value>)
        return v;
    else if constexpr (std::is_same_v<T, bool>)
        return v.is_bool() ? std::optional<T>(v.as_bool()) : std::nullopt;
    else if constexpr (std::is_integral_v<T>)
        return v.as_int(0) == v.as_int(1) ? std::optional<T>(static_cast<T>(v.as_int())) : std::nullopt;
    else if constexpr (std::is_floating_point_v<T>)
        return v.is_number() ? std::optional<T>(static_cast<T>(v.as_double())) : std::nullopt;
    else if constexpr (std::is_same_v<T, std::string>)
        return v.is_string() ? std::optional<T>(std::string(v.as_string())) : std::nullopt;
    else
        return T::from(v);
}

// A function the core calls from now on. It is never freed: the core may be in it on another thread.
template <class F> auto *keep(F &&fn) { return new std::decay_t<F>(std::forward<F>(fn)); }

// Off once the plugin unloads or the game exits: the core drops every hook by itself then.
inline bool open = false;

template <class L> int loaded(L load)
{
    using R = std::invoke_result_t<L>;
    if constexpr (std::is_void_v<R>) {
        load();
        return 0;
    } else {
        return load() ? 0 : 1;
    }
}

template <class L> int load(const SwoftyF1mHost *h, L fn)
{
    host = h;
    open = true;
    std::atexit([] { open = false; });
    return loaded(fn);
}
template <class L, class U> int load(const SwoftyF1mHost *h, L fn, U) { return load(h, fn); }

template <class L> void unload(L) { open = false; }
template <class L, class U> void unload(L, U fn)
{
    fn();
    open = false;
}

}

// A subscription or a hook. It goes when the token does; keep() leaves it in for as long as the game runs.
class [[nodiscard]] Token {
public:
    Token() = default;
    Token(Status (*drop)(std::uint32_t), std::uint32_t id) : drop_(drop), id_(id) {}
    Token(Token &&o) noexcept : drop_(std::exchange(o.drop_, nullptr)), id_(std::exchange(o.id_, 0)) {}
    Token &operator=(Token &&o) noexcept
    {
        if (this != &o) {
            reset();
            drop_ = std::exchange(o.drop_, nullptr);
            id_ = std::exchange(o.id_, 0);
        }
        return *this;
    }
    ~Token() { reset(); }

    explicit operator bool() const { return drop_; }
    std::uint32_t id() const { return id_; }
    std::uint32_t keep()
    {
        drop_ = nullptr;
        return id_;
    }
    void reset()
    {
        if (auto drop = std::exchange(drop_, nullptr); drop && detail::open)
            drop(id_);
    }

private:
    Status (*drop_)(std::uint32_t) = nullptr;
    std::uint32_t id_ = 0;
};

// The addon's id.
inline const char *addon() { return detail::has(host, &SwoftyF1mHost::addon) ? host->addon : ""; }

// A line in the core's log. Any thread.
inline void log(std::string_view line)
{
    if (const auto *t = detail::table(&SwoftyF1mHost::game); detail::has(t, &SwoftyF1mGame::log)) {
        t->log(std::string(line).c_str());
        detail::stay();
    }
}

// Whether this game can do it, by name (SWOFTY_F1M_CAP_*).
inline Status capability(const char *name) { return detail::call(&SwoftyF1mHost::game, &SwoftyF1mGame::capability, name); }

// Gives back what the addon holds of a capability, so another addon may have it.
inline Status release(const char *name) { return detail::call(&SwoftyF1mHost::game, &SwoftyF1mGame::release, name); }

// { build, screen, career_loaded, team_id, day, advancing, saving, weekend_stage, in_session }.
inline Result<json::Value> state() { return detail::parsed(detail::text(&SwoftyF1mHost::game, &SwoftyF1mGame::state)); }

// Runs fn() once on the game thread, at the next engine tick. Any thread.
template <class F> Status post(F fn)
{
    auto *kept = detail::keep(std::move(fn));
    const Status s = detail::call(
        &SwoftyF1mHost::game, &SwoftyF1mGame::post,
        +[](void *user) {
            auto *f = static_cast<F *>(user);
            (*f)();
            delete f;
        },
        static_cast<void *>(kept));
    if (!s)
        delete kept;
    return s;
}

// The addon's installed files, read only, and the folder storage writes to.
inline std::string addon_dir()
{
    const auto *t = detail::table(&SwoftyF1mHost::paths);
    const char *dir = detail::has(t, &SwoftyF1mPaths::addon_dir) ? t->addon_dir() : nullptr;
    return dir ? dir : "";
}
inline std::string data_dir()
{
    const auto *t = detail::table(&SwoftyF1mHost::paths);
    const char *dir = detail::has(t, &SwoftyF1mPaths::data_dir) ? t->data_dir() : nullptr;
    return dir ? dir : "";
}

}

// The plugin's exports: SWOFTY_F1M_PLUGIN(load) or SWOFTY_F1M_PLUGIN(load, unload). load runs once the core is up, on the
// loader's thread. It returns nothing, or true to stay loaded. unload runs only when the plugin does not stay.
#define SWOFTY_F1M_PLUGIN(...)                                                                                                   \
    extern "C" SWOFTY_F1M_EXPORT int swofty_f1m_plugin_load(const SwoftyF1mHost *host)                                           \
    {                                                                                                                            \
        return ::swofty::f1m::detail::load(host, __VA_ARGS__);                                                                   \
    }                                                                                                                            \
    extern "C" SWOFTY_F1M_EXPORT void swofty_f1m_plugin_unload(void) { ::swofty::f1m::detail::unload(__VA_ARGS__); }             \
    static_assert(true)
