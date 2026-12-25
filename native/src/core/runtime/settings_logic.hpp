#pragma once

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cwctype>
#include <string>
#include <string_view>
#include <vector>

#include "core/runtime/json.hpp"
#include "swofty_api.h"

// The addon settings' model (settings.cpp): the options read from settings.json, the commands that set them, the
// requests.json text the launcher reads back and the value an addon's read gets. test/settings_logic_test.cpp pins
// it.
namespace runtime::settings_model {

enum { SET = 1, ENABLE, RESTART };

struct State {
    json::Value value;
    std::string text, command;
};

struct Watcher {
    SwoftySettingFn fn;
    void *user;
};

// The state an option last read as, with the stamp it was read at: (stamp << 8) | state index, 0 for none.
struct Memo {
    std::atomic<uint64_t> v{0};
    Memo() = default;
    Memo(const Memo &m) : v(m.v.load(std::memory_order_relaxed)) {}
    Memo &operator=(const Memo &m)
    {
        v.store(m.v.load(std::memory_order_relaxed), std::memory_order_relaxed);
        return *this;
    }
    bool at(uint64_t stamp, size_t &state) const
    {
        uint64_t m = v.load(std::memory_order_acquire);
        state = m & 0xff;
        return stamp && m >> 8 == stamp;
    }
    void keep(uint64_t stamp, size_t state)
    {
        uint64_t want = stamp << 8 | state, cur = v.load(std::memory_order_relaxed);
        while (cur >> 8 < stamp && !v.compare_exchange_weak(cur, want, std::memory_order_release, std::memory_order_relaxed)) {
        }
    }
};

struct Option {
    std::string id;
    uint32_t type;
    std::vector<State> states;
    size_t current;
    bool requested = false;
    std::vector<Watcher> watchers;
    Memo memo;
};

struct AddonSettings {
    std::string id;
    std::vector<std::wstring> dlls;
    std::vector<std::string> enable_commands;
    std::vector<Option> options;
    int enabled = -1;
    bool active = false;
    std::string name;
};

inline bool addon_on(const std::vector<AddonSettings> &addons, std::string_view id)
{
    if (id.empty())
        return false;
    for (const auto &a : addons)
        if (a.id == id)
            return a.active;
    return false;
}

// A DLL that settings.json's plugins place in an addon folder while no addon's dlls list it (a module the launcher
// places for the session): its file name and that folder's addon id.
struct Plugin {
    std::wstring dll;
    std::string id;
};

inline bool same_file(const std::wstring &a, const std::wstring &b)
{
    if (a.size() != b.size())
        return false;
    for (size_t i = 0; i < a.size(); i++)
        if (std::towlower(a[i]) != std::towlower(b[i]))
            return false;
    return true;
}

// The addon id and file name of a plugins entry: "addons/<id>/<file>" with the file anywhere inside that folder, "mods/"
// the old root, either slash. False for an entry that is not inside an addon folder.
inline bool plugin_place(std::string_view entry, std::string &id, std::string &file)
{
    std::vector<std::string_view> parts;
    for (size_t at = 0; at <= entry.size();) {
        size_t end = std::min(entry.find_first_of("/\\", at), entry.size());
        parts.push_back(entry.substr(at, end - at));
        at = end + 1;
    }
    if (parts.size() < 3 || (parts[0] != "addons" && parts[0] != "mods") || parts[1].empty() || parts[1] == "." ||
        parts[1] == ".." || parts.back().empty())
        return false;
    id = parts[1];
    file = parts.back();
    return true;
}

// Who the loaded DLL named dll belongs to: the index of the first addon whose dlls list it, or -1 with plugin set to the
// id of the first plugin of that name (the one the loader loads) and left alone when there is none. A plugin is named
// by its addon folder and has nothing else of an addon's: no options, no enable state, no place in the profile.
inline int dll_owner(const std::vector<AddonSettings> &addons, const std::vector<Plugin> &plugins, const std::wstring &dll,
                     std::string &plugin)
{
    for (size_t i = 0; i < addons.size(); i++)
        for (const auto &d : addons[i].dlls)
            if (same_file(d, dll))
                return (int)i;
    for (const auto &p : plugins)
        if (same_file(p.dll, dll)) {
            plugin = p.id;
            break;
        }
    return -1;
}

// The plugins of settings.json's plugins list (see Plugin); wide turns UTF-8 into a module name's UTF-16.
template <class Wide>
std::vector<Plugin> placed_plugins(const json::Value &list, const std::vector<AddonSettings> &addons, Wide wide)
{
    std::vector<Plugin> out;
    for (const auto &e : list.a) {
        std::string id, file, unused;
        if (plugin_place(e.str(), id, file) && dll_owner(addons, {}, wide(file), unused) < 0)
            out.push_back({wide(file), id});
    }
    return out;
}

struct Command {
    int kind;
    size_t addon, option, state;
};

struct MfdRow {
    size_t addon, option;
};

inline constexpr const char *type_names[] = {"?", "toggle", "slider", "choice"};

inline uint32_t djb2(const std::string &s)
{
    uint32_t h = 5381;
    for (unsigned char c : s)
        h = h * 33 + c;
    return h;
}

inline std::string quote(const std::string &s)
{
    std::string out = "\"";
    for (unsigned char c : s) {
        char esc[8];
        if (c == '"' || c == '\\')
            out += '\\', out += (char)c;
        else if (c < 0x20)
            snprintf(esc, sizeof esc, "\\u%04x", c), out += esc;
        else
            out += (char)c;
    }
    return out + '"';
}

inline std::string json_of(const json::Value &v)
{
    char b[40] = "null";
    if (v.type == json::Value::Bool)
        return v.b ? "true" : "false";
    if (v.type == json::Value::Str)
        return quote(v.s);
    if (v.type == json::Value::Num && v.n == std::floor(v.n) && std::fabs(v.n) < 1e15)
        snprintf(b, sizeof b, "%lld", (long long)v.n);
    else if (v.type == json::Value::Num)
        for (int p = 1; p <= 17; p++)
            if (snprintf(b, sizeof b, "%.*g", p, v.n), strtod(b, nullptr) == v.n)
                break;
    return b;
}

inline std::string object(const std::vector<std::string> &items)
{
    std::string out = "{";
    for (size_t i = 0; i < items.size(); i++)
        out += (i ? ", " : " ") + items[i];
    return out + (items.empty() ? "}" : " }");
}

inline std::string requests_text(const std::vector<AddonSettings> &addons, const std::string &profile, unsigned long long seq,
                                 bool relaunch)
{
    std::vector<std::string> options, enabled;
    for (auto &m : addons) {
        std::vector<std::string> mine;
        for (auto &o : m.options)
            if (o.requested)
                mine.push_back(quote(o.id) + ": " + json_of(o.states[o.current].value));
        if (!mine.empty())
            options.push_back(quote(m.id) + ": " + object(mine));
        if (m.enabled >= 0)
            enabled.push_back(quote(m.id) + ": " + (m.enabled ? "true" : "false"));
    }
    return "{\n  \"schema\": 1,\n  \"profile\": " + quote(profile) + ",\n  \"seq\": " + std::to_string(seq) +
           ",\n  \"options\": " + object(options) + ",\n  \"enabled\": " + object(enabled) +
           ",\n  \"relaunch\": " + (relaunch ? "true" : "false") + "\n}\n";
}

inline SwoftySettingValue value_of(const Option &o, size_t at)
{
    const State &s = o.states[at];
    SwoftySettingValue v{o.type, 0, 0, nullptr};
    if (o.type == SWOFTY_SETTING_TOGGLE)
        v.toggle = s.value.b;
    else if (o.type == SWOFTY_SETTING_SLIDER)
        v.slider = s.value.n;
    else
        v.choice = s.value.s.c_str();
    return v;
}

inline const char *invalid(const Option &o)
{
    if (!o.type)
        return "unknown type";
    if (o.current >= o.states.size())
        return "current is not a state index";
    auto want = o.type == SWOFTY_SETTING_TOGGLE   ? json::Value::Bool
                : o.type == SWOFTY_SETTING_SLIDER ? json::Value::Num
                                                  : json::Value::Str;
    for (auto &s : o.states)
        if (s.value.type != want || (want == json::Value::Num && !std::isfinite(s.value.n)))
            return "a state value does not fit the type";
    return nullptr;
}

}
