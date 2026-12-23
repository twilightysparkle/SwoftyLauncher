#include "core/frontend/addon_page.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>
#include <swofty/ui.hpp>

#include <charconv>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <vector>

#include "core/events/addon_action.hpp"
#include "core/frontend/name_hash.hpp"
#include "core/frontend/keybind_editor.hpp"
#include "core/frontend/option_visibility.hpp"
#include "core/frontend/setting_graph.hpp"
#include "core/runtime/json.hpp"
#include "core/runtime/settings.hpp"

namespace frontend::addon_page {

namespace {

using frontend::name_hash::djb2;
using swofty::ui::ViewModel;
namespace vis = frontend::option_visibility;

struct Option {
    std::string id, label, type;
    std::vector<std::string> commands, texts, values;
    std::vector<vis::Test> tests;
    graphs::Spec graph;
    int current = 0;
    bool in_session = false;
};

struct AddonInfo {
    std::string id, name;
    bool enabled = false;
    std::vector<Option> options;
    size_t capacity = 0;
    std::vector<vis::Row> home, pause;
};

constinit std::vector<AddonInfo> addons;

class AddonPage : public ViewModel {
public:
    ~AddonPage() override { graphs::preview().close(this); }

    void on_activated() override
    {
        AddonInfo *m = find_addon();
        if (!m) {
            set_text("title", screen().c_str());
            swofty::log("[ui] view model %s: no addon for this page in settings.json", screen().c_str());
            return;
        }
        set_text("title", m->name.c_str());
        active = true;
        viewport = {};
        action = {};
        binding.clear();
        refresh(*m);
        swofty::log("[ui] view model %s: published title '%s' and %zu option row(s)", screen().c_str(), m->name.c_str(),
                    m->options.size());
    }

    void on_deactivated() override
    {
        binding.clear();
        graphs::preview().close(this);
        active = false;
    }

    void update(float) override
    {
        if (!active)
            return;
        if (action.until && GetTickCount64() >= action.until) {
            action.until = 0;
            if (auto *m = find_addon(); m && action.index < m->options.size())
                publish(*m, action.index);
        }
        if (binding.index != keybind::Editor::none) {
            if (auto *m = find_addon(); m && binding.poll(m->options, GetTickCount64(), commit_binding))
                refresh(*m);
        }
        if (revision == settings_epoch())
            return;
        if (auto *m = find_addon(); m && !layout(*m).empty())
            refresh(*m);
        else
            revision = settings_epoch();
    }

    bool on_command(const swofty::ui::Command &c) override
    {
        if (c.name && c.name == refresh_command) {
            update(0.f);
            return true;
        }
        AddonInfo *m = find_addon();
        if (!m)
            return false;
        std::string name = c.name ? c.name : "";
        auto &rows = layout(*m);
        if (!rows.empty()) {
            if (!active)
                return false;
            // A timer and the user's next input may arrive on the same frame.
            update(0.f);
            if (binding.token || (binding.guard && GetTickCount64() < binding.guard))
                return true;
            if (name.starts_with("swofty_row_"))
                return navigate(*m, name);
        }
        for (size_t i = 0; i < m->options.size(); i++) {
            Option &o = m->options[i];
            if (session_page() && !o.in_session)
                continue;
            if (!rows.empty() && !editable(rows, i))
                continue;
            if (o.type == "action") {
                if (name != "swofty_action:" + std::to_string(i))
                    continue;
                if (rows.empty() || !active || !m->enabled)
                    return false;
                auto now = GetTickCount64();
                // Only F1's pressed event is wired. Extend the guard if a device auto-repeats it.
                if (action.index == i && now < action.guard) {
                    action.guard = now + 650;
                    return true;
                }
                auto previous = action.index;
                action = {i, now + 650, now + 1200, runtime::events_addon_action(m->id, o.id, session_page())};
                if (previous != i && previous < m->options.size())
                    publish(*m, previous);
                publish(*m, i);
                return true;
            }
            if (o.type == "keybind") {
                std::string id = ":" + std::to_string(i);
                bool press = name == "swofty_bind" + id;
                int dir = name == "swofty_bind_next" + id ? 1 : name == "swofty_bind_prev" + id ? -1 : 0;
                if (!press && !dir)
                    continue;
                if (rows.empty() || !active)
                    return false;
                auto now = GetTickCount64();
                if (press && binding.index == i && binding.pending != keybind::Editor::none)
                    binding.accept(m->options, now, commit_binding);
                else
                    binding.select(m->options, i, dir, now);
                refresh(*m);
                return true;
            }
            size_t current = 0;
            if (settings_state(m->id, o.id, current, nullptr, nullptr, nullptr))
                o.current = int(current);
            int count = int(o.commands.size());
            if (!count)
                continue;
            int next = -1;
            for (int k = 0; k < count && next < 0; k++)
                if (djb2(o.commands[k].c_str()) == c.hash)
                    next = k;
            std::string tail = ":" + m->id + ":" + o.id;
            if (next < 0 && name == "swofty_next" + tail)
                next = o.type == "slider" ? (o.current + 1 < count ? o.current + 1 : o.current) : (o.current + 1) % count;
            if (next < 0 && name == "swofty_prev" + tail)
                next = o.type == "slider" ? (o.current > 0 ? o.current - 1 : 0) : (o.current + count - 1) % count;
            if (next < 0)
                continue;
            if (!settings_command(djb2(o.commands[next].c_str())))
                return false;
            if (rows.empty()) {
                o.current = next;
                publish(*m, i);
            } else {
                refresh(*m);
            }
            return true;
        }
        return false;
    }

private:
    vis::Viewport viewport;
    struct {
        size_t index = size_t(-1);
        uint64_t guard = 0, until = 0;
        bool queued = false;
    } action;
    keybind::Editor binding;
    static void commit_binding(const std::string &command) { settings_command(djb2(command.c_str())); }
    uint64_t revision = 0;
    bool active = false;

    const std::vector<vis::Row> &layout(const AddonInfo &m) const
    {
        static const std::vector<vis::Row> empty;
        if (session_page())
            return m.pause;
        // Career pages also start with swofty_addon_ but supply their own list.
        return screen().find('_', sizeof("swofty_addon_") - 1) == std::string::npos ? m.home : empty;
    }

    bool editable(const std::vector<vis::Row> &rows, size_t option) const
    {
        for (size_t i = 0; i < rows.size(); ++i)
            if (rows[i].option == option)
                return viewport.shown(i);
        return false;
    }

    void refresh(AddonInfo &m)
    {
        revision = settings_epoch();
        for (size_t i = 0; i < m.options.size(); i++) {
            auto &option = m.options[i];
            // A condition in the pause menu may depend on a main-menu-only setting.
            size_t current = 0;
            if (settings_state(m.id, option.id, current, nullptr, nullptr, nullptr))
                option.current = int(current);
        }
        if (binding.index != keybind::Editor::none && !vis::matches(m.options, binding.index))
            binding.clear();
        for (size_t i = 0; i < m.options.size(); i++) {
            auto &option = m.options[i];
            if (!session_page() || option.in_session)
                publish(m, i);
        }
        if (!layout(m).empty())
            reflow(m);
    }

    bool navigate(AddonInfo &m, const std::string &name)
    {
        size_t colon = name.find(':');
        if (colon == std::string::npos)
            return false;
        auto verb = name.substr(0, colon);
        int dir = verb == "swofty_row_up" ? -1 : verb == "swofty_row_down" ? 1 : 0;
        if (!dir && verb != "swofty_row_focus")
            return false;
        size_t row = 0;
        auto end = name.data() + name.size();
        auto result = std::from_chars(name.data() + colon + 1, end, row);
        if (result.ec != std::errc{} || result.ptr != end)
            return false;
        auto previous = viewport.cursor;
        if (!viewport.move(row, dir))
            return false;
        if (previous != viewport.cursor) {
            if (binding.index != keybind::Editor::none) {
                size_t old = binding.index;
                binding.clear();
                publish(m, old);
            }
            reflow(m);
        }
        return true;
    }

    void reflow(const AddonInfo &m)
    {
        auto &rows = layout(m);
        viewport.update(rows, m.capacity, m.options);
        auto index = viewport.shown(viewport.cursor) ? rows[viewport.cursor].option : vis::none;
        if (m.enabled && index < m.options.size() && !m.options[index].graph.id.empty())
            graphs::preview().select(this, m.id, m.options[index].graph, revision);
        else
            graphs::preview().close(this);
        for (size_t i = 0; i < rows.size(); ++i) {
            std::string index = std::to_string(i);
            set_bool(("row" + index).c_str(), viewport.rows[i]);
            if (rows[i].heading)
                set_bool(("heading" + index).c_str(), viewport.headings[i]);
        }
        // The F1 decision node only focuses after the new hit targets are in place.
        auto cursor = viewport.cursor == vis::none ? "none" : "r" + std::to_string(viewport.cursor);
        set_text("cursor", cursor.c_str());
    }

    bool session_page() const { return screen().starts_with("swofty_addon_session_"); }

    AddonInfo *find_addon()
    {
        auto &list = addons;
        size_t at = screen().find_last_of('_');
        if (at == std::string::npos)
            return nullptr;
        int index = atoi(screen().c_str() + at + 1);
        if (index < 0 || size_t(index) >= list.size())
            return nullptr;
        auto &addon = list[size_t(index)];
        return session_page() && !addon.enabled ? nullptr : &addon;
    }

    void publish(const AddonInfo &m, size_t i)
    {
        const Option &o = m.options[i];
        char key[64];
        auto prop = [&](const char *leaf) {
            snprintf(key, sizeof key, "o%zu.%s", i, leaf);
            return key;
        };
        int count = int(o.commands.size());
        set_text(prop("label"), o.label.c_str());
        if (o.type == "action") {
            const char *status = m.enabled ? "Select" : "Addon off";
            if (action.index == i && action.until)
                status = action.queued ? "Queued" : "Unavailable";
            set_text(prop("text"), status);
            return;
        }
        if (o.type == "keybind") {
            auto label = size_t(o.current) < o.texts.size() ? o.texts[size_t(o.current)] : "Unassigned";
            if (binding.index == i)
                label = binding.message;
            else if (!keybind::Editor::conflict(m.options, i, size_t(o.current)).empty())
                label = "! " + label;
            set_text(prop("text"), label.c_str());
            return;
        }
        set_text(prop("text"), o.current >= 0 && o.current < int(o.texts.size()) ? o.texts[size_t(o.current)].c_str() : "");
        set_int(prop("index"), o.current);
        set_int(prop("value"), o.current);
        set_int(prop("min"), 0);
        set_int(prop("max"), count > 0 ? count - 1 : 0);
        set_int(prop("step"), 1);
        set_bool(prop("is_slider"), o.type == "slider");
    }
};

SWOFTY_VIEW_MODEL("swofty_addon_", AddonPage)

}

void load(const std::wstring &settings_path)
{
    HANDLE f = CreateFileW(settings_path.c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr, OPEN_EXISTING, 0, nullptr);
    if (f == INVALID_HANDLE_VALUE)
        return;
    std::string text;
    LARGE_INTEGER size{};
    if (GetFileSizeEx(f, &size) && size.QuadPart > 0 && size.QuadPart < (16 << 20)) {
        text.resize(size_t(size.QuadPart));
        DWORD got = 0;
        if (!ReadFile(f, text.data(), DWORD(text.size()), &got, nullptr))
            text.clear();
    }
    CloseHandle(f);
    json::Value doc;
    if (text.empty() || !json::parse(text, doc))
        return;
    for (auto &jm : doc.field("addons", "mods").a) {
        AddonInfo m;
        m.id = jm["id"].str();
        m.name = jm["name"].str(m.id.c_str());
        m.enabled = jm["enabled"].type != json::Value::Bool || jm["enabled"].b;
        auto &pages = jm["option_pages"];
        m.capacity = size_t(pages["capacity"].num(0));
        auto read_rows = [&](const char *key, std::vector<vis::Row> &rows) {
            for (auto &row : pages[key].a)
                rows.push_back({size_t(row["option"].num(-1)), row["heading"].b});
        };
        read_rows("home", m.home);
        read_rows("pause", m.pause);
        for (auto &jo : jm["options"].a) {
            Option o;
            o.id = jo["id"].str();
            o.label = jo["label"].str(o.id.c_str());
            o.type = jo["type"].str();
            const auto &graph = jo["graph"];
            if (graph.type == json::Value::Obj && jo["binds"].str() == "native" && o.type != "action") {
                auto colour = graph["colour"].str();
                o.graph = {graph["id"].str(), graph["label"].str(), graph["x"].str() == "ms",
                           colour == "green" ? 0x54f0aaffu
                           : colour == "red" ? 0xff586affu
                                             : 0xffffffffu};
            }
            o.in_session = jo["in_session"].type == json::Value::Bool && jo["in_session"].b && jo["binds"].str() == "native" &&
                           !(jo["hidden"].type == json::Value::Bool && jo["hidden"].b);
            o.current = int(jo["current"].num(0));
            for (auto &t : jo["visible_when"].a)
                o.tests.push_back({size_t(t["source"].num(-1)), size_t(t["state"].num(-1)), t["negate"].b});
            for (auto &st : jo["states"].a) {
                if (o.type == "keybind")
                    o.values.push_back(st["value"].str());
                o.commands.push_back(st["command"].str());
                o.texts.push_back(st["text"].str());
            }
            m.options.push_back(std::move(o));
        }
        addons.push_back(std::move(m));
    }
}

size_t count() { return addons.size(); }

}
