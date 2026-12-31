#include "core/runtime/settings.hpp"

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <atomic>
#include <cmath>
#include <cstdio>
#include <set>
#include <string>
#include <unordered_map>
#include <vector>
#include "core/runtime/json.hpp"
#include "core/runtime/settings_logic.hpp"
#include "core/registry/older.hpp"
#include "core/runtime/runtime.hpp"
#include "core/runtime/write_behind.hpp"
#include "core/career/hub_tab.hpp"
#include "core/frontend/ui_vm.hpp"
#include "core/frontend/keybind_capture.hpp"
#include "core/frontend/setting_graph.hpp"
#include "swofty_api.h"

namespace {

using namespace runtime::settings_model;

struct Owner {
    int addon;
    std::string dll, plugin;
};

struct Site {
    const void *from;
    const Owner *owner;
};

SwoftyApi *api;
SRWLOCK lock = SRWLOCK_INIT, io = SRWLOCK_INIT;
bool loaded, relaunch;
unsigned long long seq;
std::string profile;
std::wstring requests;
std::vector<AddonSettings> addons;
std::vector<Plugin> plugins;
std::vector<MfdRow> mfd_rows;
std::unordered_map<uint32_t, Command> commands;
std::unordered_map<HMODULE, Owner> owners;
std::set<std::string> warned;
std::atomic<uint64_t> epoch{0};
std::atomic<swofty_core::registry::Store *> memo_store{nullptr};
thread_local Site sites[8];
thread_local unsigned next_site;

std::wstring wide(const std::string &s)
{
    std::wstring w(s.size(), L'\0');
    w.resize(MultiByteToWideChar(CP_UTF8, 0, s.data(), (int)s.size(), w.data(), (int)w.size()));
    return w;
}

std::string utf8(const std::wstring &w)
{
    std::string s(w.size() * 3, '\0');
    s.resize(WideCharToMultiByte(CP_UTF8, 0, w.data(), (int)w.size(), s.data(), (int)s.size(), nullptr, nullptr));
    return s;
}

std::wstring full(const std::wstring &p)
{
    wchar_t buf[MAX_PATH * 2];
    DWORD n = GetFullPathNameW(p.c_str(), MAX_PATH * 2, buf, nullptr);
    return n && n < MAX_PATH * 2 ? std::wstring(buf, n) : p;
}

std::wstring base_name(const std::wstring &p)
{
    size_t slash = p.find_last_of(L"\\/");
    return slash == std::wstring::npos ? p : p.substr(slash + 1);
}

std::string read_file(const std::wstring &path)
{
    std::string out;
    if (FILE *f = _wfopen(path.c_str(), L"rb")) {
        char buf[65536];
        for (size_t n; (n = fread(buf, 1, sizeof buf, f));)
            out.append(buf, n);
        fclose(f);
    }
    return out;
}

DWORD write_requests(const std::string &text)
{
    namespace wq = runtime::write_queue;
    auto data = std::make_shared<const std::string>(text);
    auto job = [path = requests, data] {
        for (size_t i = path.find_first_of(L"\\/", 3); i != std::wstring::npos; i = path.find_first_of(L"\\/", i + 1))
            CreateDirectoryW(path.substr(0, i).c_str(), nullptr);
        if (runtime::write_behind::write_whole(path, *data))
            return wq::Result{};
        DWORD e = GetLastError();
        return wq::Result{int(e ? e : ERROR_WRITE_FAULT), "error " + std::to_string(e),
                          runtime::write_behind::worth_retrying(path, e)};
    };
    auto out = runtime::write_behind::queue().submit("settings requests", {{requests, wq::Kind::replace, data, {}}}, job,
                                                     runtime::write_behind::cannot_wait());
    return out.state == wq::Outcome::full ? ERROR_NOT_ENOUGH_MEMORY : DWORD(out.result.code);
}

BOOL CALLBACK close_main(HWND h, LPARAM count)
{
    DWORD pid = 0;
    GetWindowThreadProcessId(h, &pid);
    if (pid == GetCurrentProcessId() && IsWindowVisible(h) && !GetWindow(h, GW_OWNER) && PostMessageW(h, WM_CLOSE, 0, 0))
        ++*reinterpret_cast<int *>(count);
    return TRUE;
}

namespace older = swofty_core::registry::older;

swofty::json::Value to_record_value(const json::Value &v)
{
    if (v.type == json::Value::Bool)
        return swofty::json::Value(v.b);
    if (v.type == json::Value::Num)
        return v.n == std::floor(v.n) && std::fabs(v.n) < 9e15 ? swofty::json::Value(int64_t(v.n)) : swofty::json::Value(v.n);
    if (v.type == json::Value::Str)
        return swofty::json::Value(v.s);
    return swofty::json::Value();
}

std::vector<older::OptionState> option_states(const Option &o)
{
    std::vector<older::OptionState> out;
    for (auto &st : o.states)
        out.push_back({st.text, to_record_value(st.value)});
    return out;
}

void put_option(const std::string &addon, const Option &o)
{
    if (addon.empty())
        return;
    older::put(runtime::older_store(), addon, older::OPTION, o.id,
               older::option_record(type_names[o.type], option_states(o), o.current), "settings.json options");
}

void add_command(const std::string &name, Command c)
{
    if (!name.empty() && !commands.try_emplace(djb2(name), c).second)
        api->log("[settings] command %s has the same djb2 hash as another command; ignored", name.c_str());
}

const Owner *owner_of(const void *addr)
{
    HMODULE m = nullptr;
    GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                       reinterpret_cast<LPCWSTR>(addr), &m);
    AcquireSRWLockShared(&lock);
    auto it = owners.find(m);
    const Owner *known = it == owners.end() ? nullptr : &it->second;
    ReleaseSRWLockShared(&lock);
    if (known)
        return known;
    wchar_t path[MAX_PATH] = {};
    GetModuleFileNameW(m, path, MAX_PATH);
    std::wstring dll = base_name(path);
    Owner o{-1, utf8(dll), {}};
    o.addon = dll_owner(addons, plugins, dll, o.plugin);
    AcquireSRWLockExclusive(&lock);
    const Owner *out = &owners.try_emplace(m, o).first->second;
    ReleaseSRWLockExclusive(&lock);
    return out;
}

Option *find_option(const Owner *w, const char *id)
{
    if (w->addon < 0)
        return nullptr;
    for (auto &o : addons[w->addon].options)
        if (o.id == id)
            return &o;
    return nullptr;
}

// A caller's return address names its module for the life of the process, so each thread keeps its last
// few callers and skips GetModuleHandleExW, which takes the loader lock under Wine.
const Owner *caller(const void *from)
{
    for (auto &s : sites)
        if (s.from == from)
            return s.owner;
    const Owner *w = owner_of(from);
    sites[next_site++ % 8] = {from, w};
    return w;
}

// What an option's value is read at: the store's generation, which moves on every change to the store
// (a settings write's put, a layer, a profile or career change, a reload), plus the settings epoch, which
// moves on every settings command. Both only grow, so the sum moves when either does. 0 means do not
// use a memo: no store yet, or a get on this thread would wait for a career load.
uint64_t stamp(const swofty_core::registry::Store *st)
{
    if (!st || st->would_wait())
        return 0;
    uint64_t e = epoch.load(std::memory_order_acquire);
    return st->generation() + e;
}

size_t read_option(const Owner *w, Option &o)
{
    namespace reg = swofty_core::registry;
    reg::Store &st = runtime::older_store();
    memo_store.store(&st, std::memory_order_release);
    uint64_t at_stamp = stamp(&st);
    reg::Record r = st.get(older::OPTION, addons[w->addon].id + "/" + o.id);
    swofty::json::Value rec = r.status == reg::Status::ok ? r.value : swofty::json::Value();
    AcquireSRWLockShared(&lock);
    size_t state = older::option_current(rec, option_states(o), o.current);
    ReleaseSRWLockShared(&lock);
    if (r.status != reg::Status::late && state < 0x100)
        o.memo.keep(at_stamp, state);
    return state;
}

}

namespace {
std::string settings_text;
}

namespace runtime {
const std::string &settings_json_text() { return settings_text; }
}

void settings_attach(SwoftyApi *a, const std::wstring &dir)
{
    api = a;
    std::wstring path = full(dir + L"..\\..\\settings.json");
    std::string text = read_file(path);
    settings_text = text;
    json::Value doc;
    if (text.empty())
        return api->log("[settings] no settings.json; every addon setting keeps its code default");
    if (!json::parse(text, doc) || doc["schema"].num() != 1)
        return api->log("[settings] %ls is unreadable or not schema 1; every addon setting keeps its code default", path.c_str());
    profile = doc["profile"].str();
    std::string req = doc["requests"].str();
    requests = full(req.empty() ? dir + L"..\\..\\requests.json" : wide(req));
    size_t count = 0;
    for (auto &jm : doc.field("addons", "mods").a) {
        AddonSettings m{jm["id"].str(), {}, {}, {}};
        for (auto &d : jm["dlls"].a)
            m.dlls.push_back(base_name(wide(d.str())));
        for (auto &c : jm["enable_commands"].a)
            m.enable_commands.push_back(c.str());
        for (auto &jo : jm["options"].a) {
            if (jo["type"].str() == "action")
                continue; // A UI event has no setting, watcher or requests.json entry.
            Option o{jo["id"].str(), 0, {}, (size_t)jo["current"].num(-1), false, {}, {}};
            if (jo["type"].str() == "keybind") {
                o.type = SWOFTY_SETTING_CHOICE;
                if (jm["enabled"].type != json::Value::Bool || jm["enabled"].b)
                    frontend::keybind::wanted.store(true);
            }
            for (uint32_t t = 1; t < 4; t++)
                if (jo["type"].str() == type_names[t])
                    o.type = t;
            for (auto &s : jo["states"].a)
                o.states.push_back({s["value"], s["text"].str(), s["command"].str()});
            if (const char *why = invalid(o))
                api->log("[settings] %s.%s: %s; option ignored", m.id.c_str(), o.id.c_str(), why);
            else
                m.options.push_back(std::move(o)), count++;
        }
        bool on = jm["enabled"].type == json::Value::Bool ? jm["enabled"].b : true;
        if (on && !m.dlls.empty())
            for (const auto &jo : jm["options"].a)
                if (jo["graph"].type == json::Value::Obj)
                    frontend::graphs::wanted.store(true);
        m.active = on;
        m.name = jm["name"].str(m.id.c_str());
        for (auto &r : jm["mfd"]["rows"].a)
            for (size_t j = 0; on && j < m.options.size(); j++)
                if (m.options[j].id == r.str() && mfd_rows.size() < 8)
                    mfd_rows.push_back({addons.size(), j});
        addons.push_back(std::move(m));
    }
    plugins = placed_plugins(doc["plugins"], addons, wide);
    for (auto &p : plugins)
        api->log("[settings] plugin %s is named %s, the addon folder settings.json places it in; no addon lists it",
                 utf8(p.dll).c_str(), p.id.c_str());
    for (size_t i = 0; i < addons.size(); i++) {
        for (size_t k = 0; k < addons[i].enable_commands.size() && k < 2; k++)
            add_command(addons[i].enable_commands[k], {ENABLE, i, 0, k});
        for (size_t j = 0; j < addons[i].options.size(); j++)
            for (size_t k = 0; k < addons[i].options[j].states.size(); k++)
                add_command(addons[i].options[j].states[k].command, {SET, i, j, k});
    }
    add_command(doc["restart_command"].str(), {RESTART, 0, 0, 0});
    loaded = true;
    for (auto &m : addons)
        for (auto &o : m.options)
            put_option(m.id, o);
    api->log("[settings] %ls: profile '%s', %zu addon(s), %zu option(s), %zu command(s); requests file %ls", path.c_str(),
             profile.c_str(), addons.size(), count, commands.size(), requests.c_str());
}

size_t settings_mfd_rows() { return mfd_rows.size(); }

bool settings_mfd_step(size_t row, int dir)
{
    if (row >= mfd_rows.size())
        return false;
    AcquireSRWLockExclusive(&lock);
    const Option &o = addons[mfd_rows[row].addon].options[mfd_rows[row].option];
    size_t n = o.states.size(), at = o.current < n ? o.current : 0;
    std::string command = n ? o.states[(at + n + (dir < 0 ? n - 1 : 1)) % n].command : std::string();
    ReleaseSRWLockExclusive(&lock);
    return !command.empty() && settings_command(djb2(command));
}

std::vector<SettingsAddonName> settings_addon_names()
{
    std::vector<SettingsAddonName> out;
    if (!loaded)
        return out;
    AcquireSRWLockShared(&lock);
    for (const auto &a : addons)
        if (a.active)
            out.push_back({a.id, a.name});
    ReleaseSRWLockShared(&lock);
    return out;
}

std::string settings_addon(const void *from, std::string &dll)
{
    const Owner *w = owner_of(from);
    dll = w->dll;
    return w->addon < 0 ? w->plugin : addons[w->addon].id;
}

int settings_addon_native(const char *id)
{
    if (!loaded || !id || !*id)
        return -1;
    AcquireSRWLockShared(&lock);
    int native = -1;
    for (auto &a : addons)
        if (a.id == id)
            native = a.dlls.empty() ? 0 : 1;
    ReleaseSRWLockShared(&lock);
    return native;
}

bool settings_addon_on(const char *id)
{
    if (!loaded || !id || !*id)
        return false;
    AcquireSRWLockShared(&lock);
    bool on = addon_on(addons, id);
    ReleaseSRWLockShared(&lock);
    return on;
}

namespace {

int addons_api_on(const char *id) { return settings_addon_on(id) ? 1 : 0; }

const SwoftyAddons addons_table = {
    sizeof(SwoftyAddons),
    SWOFTY_ADDONS_VERSION,
    addons_api_on,
};

int graph_request(SwoftySettingGraphRequest *out)
{
    auto &preview = frontend::graphs::preview();
    if (!loaded || !preview.showing())
        return 0;
    const Owner *w = caller(__builtin_return_address(0));
    return w->addon >= 0 && preview.request(addons[w->addon].id, out, GetTickCount64());
}

int graph_publish(uint64_t ticket, uint32_t span, const float *samples, uint32_t count)
{
    auto &preview = frontend::graphs::preview();
    if (!loaded || !preview.showing())
        return 0;
    const Owner *w = caller(__builtin_return_address(0));
    return w->addon >= 0 && preview.publish(addons[w->addon].id, ticket, span, samples, count, GetTickCount64());
}

const SwoftySettingGraphs graphs_table{sizeof(SwoftySettingGraphs), SWOFTY_SETTING_GRAPHS_VERSION, graph_request, graph_publish};

}

extern "C" __declspec(dllexport) const SwoftyAddons *SwoftyCoreAddons(void) { return &addons_table; }

extern "C" __declspec(dllexport) const SwoftySettingGraphs *SwoftyCoreSettingGraphs(uint32_t version)
{
    return version == SWOFTY_SETTING_GRAPHS_VERSION ? &graphs_table : nullptr;
}

int settings_get(const char *id, uint32_t type, SwoftySettingValue *out)
{
    const void *from = __builtin_return_address(0);
    if (!loaded || !id)
        return 0;
    const Owner *w = caller(from);
    Option *o = find_option(w, id);
    if (o && o->type == type) {
        size_t state = 0;
        if (out && !o->memo.at(stamp(memo_store.load(std::memory_order_acquire)), state))
            state = read_option(w, *o);
        if (out)
            *out = value_of(*o, state);
        return 1;
    }
    AcquireSRWLockExclusive(&lock);
    bool warn = warned.insert((w->addon < 0 ? w->dll : addons[w->addon].id) + '\n' + id).second;
    ReleaseSRWLockExclusive(&lock);
    const char *want = type < 4 ? type_names[type] : "?";
    if (warn && w->addon < 0)
        api->log("[settings] %s asked for %s, but no addon in settings.json lists that dll; the code default is used",
                 w->dll.c_str(), id);
    else if (warn && !o)
        api->log("[settings] %s (%s): no option %s in settings.json; the code default is used", w->dll.c_str(),
                 addons[w->addon].id.c_str(), id);
    else if (warn)
        api->log("[settings] %s (%s): %s is a %s option, the code reads a %s; the code default is used", w->dll.c_str(),
                 addons[w->addon].id.c_str(), id, type_names[o->type], want);
    return 0;
}

int settings_watch(const char *id, SwoftySettingFn fn, void *user)
{
    const void *from = __builtin_return_address(0);
    if (!loaded || !id || !fn)
        return 0;
    const Owner *w = owner_of(from);
    AcquireSRWLockExclusive(&lock);
    Option *o = find_option(w, id);
    if (o)
        o->watchers.push_back({fn, user});
    ReleaseSRWLockExclusive(&lock);
    return o != nullptr;
}

bool settings_state(const std::string &addon, const std::string &option, size_t &current, std::vector<std::string> *texts,
                    std::vector<std::string> *commands, std::vector<std::string> *values)
{
    AcquireSRWLockShared(&lock);
    bool found = false;
    for (auto &m : addons) {
        if (m.id != addon)
            continue;
        for (auto &o : m.options) {
            if (o.id != option)
                continue;
            current = o.current;
            for (auto &st : o.states) {
                if (texts)
                    texts->push_back(st.text);
                if (commands)
                    commands->push_back(st.command);
                if (values)
                    values->push_back(st.value.type == json::Value::Str    ? st.value.s
                                      : st.value.type == json::Value::Bool ? (st.value.b ? "true" : "false")
                                                                           : std::to_string(st.value.n));
            }
            found = true;
        }
    }
    ReleaseSRWLockShared(&lock);
    return found;
}

uint64_t settings_epoch() { return epoch.load(std::memory_order_acquire); }

bool settings_command(uint32_t hash)
{
    auto it = commands.find(hash);
    if (it == commands.end())
        return false;
    const Command c = it->second;
    AddonSettings *m = c.kind == RESTART ? nullptr : &addons[c.addon];
    Option *o = c.kind == SET ? &m->options[c.option] : nullptr;
    std::vector<Watcher> call;
    SwoftySettingValue v{};
    Option changed;
    AcquireSRWLockExclusive(&io);
    AcquireSRWLockExclusive(&lock);
    if (o) {
        o->current = c.state;
        o->requested = true;
        epoch.fetch_add(1, std::memory_order_acq_rel);
        call = o->watchers;
        v = value_of(*o, o->current);
        changed = *o;
    } else if (m) {
        m->enabled = (int)c.state;
    } else {
        relaunch = true;
    }
    unsigned long long n = ++seq;
    std::string text = requests_text(addons, profile, seq, relaunch);
    ReleaseSRWLockExclusive(&lock);
    if (o)
        put_option(m->id, changed);
    if (o)
        api->log("[settings] %s.%s = %s", m->id.c_str(), o->id.c_str(), o->states[c.state].text.c_str());
    else if (m)
        api->log("[settings] %s: %s from the next launch", m->id.c_str(), c.state ? "enabled" : "disabled");
    else
        api->log("[settings] restart requested: relaunch = true");
    for (size_t k = 0; o && k < mfd_rows.size(); k++)
        if (mfd_rows[k].addon == c.addon && mfd_rows[k].option == c.option)
            frontend::ui_vm_set_path("ui_menu_data.swofty.m" + std::to_string(k), 0, o->states[c.state].text.c_str());
    DWORD err = write_requests(text);
    ReleaseSRWLockExclusive(&io);
    if (err)
        api->log("[settings] writing requests file %ls (seq %llu) failed, error %lu", requests.c_str(), n, err);
    for (auto &w : call)
        w.fn(o->id.c_str(), &v, w.user);
    if (o)
        hub_option_changed(m->id, o->id);
    if (c.kind == RESTART) {
        int closed = 0;
        EnumWindows(close_main, reinterpret_cast<LPARAM>(&closed));
        api->log("[settings] restart: WM_CLOSE posted to %d main window(s)", closed);
    }
    return true;
}
