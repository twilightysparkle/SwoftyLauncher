// SPDX-License-Identifier: MIT
#pragma once
#include <string>
#include <type_traits>
#include <vector>
#include <swofty_f1m/host.hpp>

// The game's Unreal objects by name: find one, read and write its properties, call its functions, and hook a function.
// Everything here but dropping a hook is for the game thread: an event, a hook, or a post job.

namespace swofty::f1m::ue {

struct Property {
    void *at = nullptr;
    std::uint32_t size = 0;
    // "IntProperty".
    std::string type;
};

// An object, held by a handle: once the engine has destroyed it every call is refused.
class Object {
public:
    Object() = default;
    explicit Object(SwoftyF1mObject handle) : handle_(handle) {}

    explicit operator bool() const { return handle_ != 0; }
    bool operator==(const Object &) const = default;
    SwoftyF1mObject handle() const { return handle_; }

    Result<std::string> path() const { return detail::text(&SwoftyF1mHost::ue, &SwoftyF1mUe::path, handle_); }

    // "A.B" reads into a struct and "A[2]" into an array. T is json::Value, bool, a number, std::string or Object.
    template <class T = json::Value> Result<T> get(const char *property) const
    {
        const auto v = detail::parsed(detail::text(&SwoftyF1mHost::ue, &SwoftyF1mUe::get, handle_, property));
        if (!v)
            return v.status;
        auto as = detail::as<T>(*v);
        if (!as)
            return Status{Code::failed, "the property has a value of another type"};
        return std::move(*as);
    }

    Status set(const char *property, const json::Value &value) const
    {
        return detail::call(&SwoftyF1mHost::ue, &SwoftyF1mUe::set, handle_, property, json::dump(value).c_str());
    }
    Status set(const char *property, Object value) const { return set(property, json::Value(value.handle_)); }

    // Calls a function with its parameters by name. The result has its return value ("ReturnValue") and out parameters.
    Result<json::Value> call(const char *function, const json::Value &args = json::Object()) const
    {
        std::string buf(64 * 1024, '\0');
        std::size_t len = 0;
        const Status s = detail::call(&SwoftyF1mHost::ue, &SwoftyF1mUe::call, handle_, function, json::dump(args).c_str(),
                                      buf.data(), buf.size(), &len);
        if (!s)
            return s;
        buf.resize(len);
        return detail::parsed(Result<std::string>(std::move(buf)));
    }

    // Where the property is, for one read often. The address is good until the game thread returns to the engine.
    Result<Property> property(const char *name) const
    {
        Property p;
        char type[128] = {};
        const Status s =
            detail::call(&SwoftyF1mHost::ue, &SwoftyF1mUe::property, handle_, name, &p.at, &p.size, &type[0], sizeof type);
        if (!s)
            return s;
        p.type = type;
        return p;
    }

    static std::optional<Object> from(const json::Value &v)
    {
        return v.is_int() ? std::optional(Object(static_cast<SwoftyF1mObject>(v.as_int()))) : std::nullopt;
    }

private:
    SwoftyF1mObject handle_ = 0;
};

// The first live object of a class, without its U or A, and of that name when one is given.
inline Result<Object> find(const char *cls, const char *name = nullptr)
{
    SwoftyF1mObject out = 0;
    const Status s = detail::call(&SwoftyF1mHost::ue, &SwoftyF1mUe::find, cls, name, &out);
    return s ? Result<Object>(Object(out)) : Result<Object>(s);
}

// Every live object of a class or of one that derives from it.
inline Result<std::vector<Object>> all(const char *cls)
{
    std::vector<SwoftyF1mObject> handles(256);
    std::size_t count = 0;
    for (int tries = 0; tries < 3; tries++) {
        const Status s = detail::call(&SwoftyF1mHost::ue, &SwoftyF1mUe::all, cls, handles.data(), handles.size(), &count);
        if (!s)
            return s;
        if (count <= handles.size())
            break;
        handles.resize(count);
    }
    std::vector<Object> out;
    for (std::size_t i = 0; i < count && i < handles.size(); i++)
        out.emplace_back(handles[i]);
    return out;
}

namespace hooks {

inline Status drop(std::uint32_t token) { return detail::call(&SwoftyF1mHost::ue, &SwoftyF1mUe::unhook, token); }

template <class F> int run(SwoftyF1mObject self, const char *args, void *user)
{
    auto &fn = *static_cast<F *>(user);
    if constexpr (std::is_void_v<std::invoke_result_t<F &, Object, const json::Value &>>) {
        fn(Object(self), detail::parsed(args));
        return 1;
    } else {
        return fn(Object(self), detail::parsed(args)) ? 1 : 0;
    }
}

template <class F> Result<Token> add(const char *function, bool before, F fn, std::int32_t priority)
{
    std::uint32_t token = 0;
    auto *kept = detail::keep(std::move(fn));
    const SwoftyF1mFunctionFn handler = run<F>, none = nullptr;
    const Status s = detail::call(&SwoftyF1mHost::ue, &SwoftyF1mUe::hook, function, before ? handler : none,
                                  before ? none : handler, static_cast<void *>(kept), priority, &token);
    if (s)
        return Token(drop, token);
    delete kept;
    return s;
}

}

// Calls fn(ue::Object self, const json::Value &args) before "/Script/<Package>.<Class>:<Function>" runs. One that returns
// false keeps the function from running.
template <class F> Result<Token> before(const char *function, F fn, std::int32_t priority = 0)
{
    return hooks::add(function, true, std::move(fn), priority);
}

// The same after it ran; args then has its return value and out parameters too.
template <class F> Result<Token> after(const char *function, F fn, std::int32_t priority = 0)
{
    return hooks::add(function, false, std::move(fn), priority);
}

}
