// Host-native unit test for the addon settings' model (native/src/core/runtime/settings_logic.hpp): the requests.json
// text, the JSON of each state value, the option checks, the value an addon's read gets, the command hash and the
// read memo.
// Built and run by native/test/run_tests.sh settings_logic.

#include "core/runtime/settings_logic.hpp"

#include <cstdio>
#include <string>

namespace sm = runtime::settings_model;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

static json::Value value(const char *text)
{
    json::Value v;
    json::parse(text, v);
    return v;
}

static sm::Option option(const char *id, uint32_t type, std::initializer_list<const char *> values, size_t current)
{
    sm::Option o{id, type, {}, current, false, {}, {}};
    for (const char *v : values)
        o.states.push_back({value(v), std::string("text ") + v, std::string("cmd_") + id});
    return o;
}

static void json_text()
{
    CHECK(sm::quote("plain") == "\"plain\"");
    CHECK(sm::quote("a\"b\\c\n\x01") == "\"a\\\"b\\\\c\\u000a\\u0001\"");
    CHECK(sm::json_of(value("true")) == "true");
    CHECK(sm::json_of(value("false")) == "false");
    CHECK(sm::json_of(value("42")) == "42");
    CHECK(sm::json_of(value("-7")) == "-7");
    CHECK(sm::json_of(value("0.1")) == "0.1");
    CHECK(sm::json_of(value("2.5")) == "2.5");
    CHECK(sm::json_of(value("1e20")) == "1e+20");
    CHECK(sm::json_of(value("\"hard\"")) == "\"hard\"");
    CHECK(sm::json_of(value("null")) == "null");
    CHECK(sm::object({}) == "{}");
    CHECK(sm::object({"\"a\": 1", "\"b\": 2"}) == "{ \"a\": 1, \"b\": 2 }");
}

static void requests()
{
    std::vector<sm::AddonSettings> addons;
    CHECK(sm::requests_text(addons, "Default", 0, false) ==
          "{\n  \"schema\": 1,\n  \"profile\": \"Default\",\n  \"seq\": 0,\n  \"options\": {},\n  \"enabled\": {},\n"
          "  \"relaunch\": false\n}\n");
    sm::AddonSettings a{"example.hud", {}, {}, {}};
    a.options.push_back(option("mode", SWOFTY_SETTING_CHOICE, {"\"off\"", "\"compact\"", "\"full\""}, 2));
    a.options.push_back(option("scale", SWOFTY_SETTING_SLIDER, {"0.5", "1", "1.25"}, 2));
    a.options.push_back(option("show", SWOFTY_SETTING_TOGGLE, {"false", "true"}, 1));
    a.options[0].requested = a.options[1].requested = true;
    sm::AddonSettings b{"example.audio", {}, {}, {}};
    b.enabled = 0;
    sm::AddonSettings c{"example.cars", {}, {}, {}};
    c.options.push_back(option("pack", SWOFTY_SETTING_CHOICE, {"\"2024\""}, 0));
    c.enabled = 1;
    addons = {a, b, c};
    CHECK(sm::requests_text(addons, "League \"A\"", 17, true) ==
          "{\n  \"schema\": 1,\n  \"profile\": \"League \\\"A\\\"\",\n  \"seq\": 17,\n"
          "  \"options\": { \"example.hud\": { \"mode\": \"full\", \"scale\": 1.25 } },\n"
          "  \"enabled\": { \"example.audio\": false, \"example.cars\": true },\n  \"relaunch\": true\n}\n");
}

static void options()
{
    CHECK(!sm::invalid(option("show", SWOFTY_SETTING_TOGGLE, {"false", "true"}, 0)));
    CHECK(!sm::invalid(option("scale", SWOFTY_SETTING_SLIDER, {"0.5", "2"}, 1)));
    CHECK(!sm::invalid(option("mode", SWOFTY_SETTING_CHOICE, {"\"a\""}, 0)));
    CHECK(std::string(sm::invalid(option("x", 0, {"true"}, 0))) == "unknown type");
    CHECK(std::string(sm::invalid(option("x", SWOFTY_SETTING_TOGGLE, {"true"}, 1))) == "current is not a state index");
    CHECK(std::string(sm::invalid(option("x", SWOFTY_SETTING_TOGGLE, {}, 0))) == "current is not a state index");
    CHECK(std::string(sm::invalid(option("x", SWOFTY_SETTING_TOGGLE, {"true", "1"}, 0))) ==
          "a state value does not fit the type");
    CHECK(std::string(sm::invalid(option("x", SWOFTY_SETTING_CHOICE, {"\"a\"", "2"}, 0))) ==
          "a state value does not fit the type");
    CHECK(std::string(sm::type_names[SWOFTY_SETTING_SLIDER]) == "slider");

    sm::Option t = option("show", SWOFTY_SETTING_TOGGLE, {"false", "true"}, 0);
    SwoftySettingValue v = sm::value_of(t, 1);
    CHECK(v.type == SWOFTY_SETTING_TOGGLE && v.toggle == 1 && v.slider == 0 && !v.choice);
    sm::Option s = option("scale", SWOFTY_SETTING_SLIDER, {"0.5", "1.25"}, 0);
    v = sm::value_of(s, 1);
    CHECK(v.type == SWOFTY_SETTING_SLIDER && v.slider == 1.25 && !v.toggle && !v.choice);
    sm::Option c = option("mode", SWOFTY_SETTING_CHOICE, {"\"off\"", "\"full\""}, 0);
    v = sm::value_of(c, 1);
    CHECK(v.type == SWOFTY_SETTING_CHOICE && std::string(v.choice) == "full");
}

static void commands_and_memo()
{
    CHECK(sm::djb2("") == 5381u);
    CHECK(sm::djb2("a") == 5381u * 33 + 'a');
    CHECK(sm::djb2("swofty_hud_mode_full") == sm::djb2(std::string("swofty_hud_mode_full")));
    CHECK(sm::djb2("ab") != sm::djb2("ba"));

    sm::Memo m;
    size_t state = 9;
    CHECK(!m.at(1, state) && state == 0);
    m.keep(5, 2);
    CHECK(m.at(5, state) && state == 2);
    CHECK(!m.at(6, state));
    CHECK(!m.at(0, state));
    m.keep(4, 1);
    CHECK(m.at(5, state) && state == 2);
    m.keep(7, 3);
    CHECK(m.at(7, state) && state == 3);
    sm::Memo copy = m;
    CHECK(copy.at(7, state) && state == 3);
}

static void addon_enabled_queries()
{
    sm::AddonSettings native_on{"swofty.rnd-tyres-thermal", {L"rnd.dll"}, {}, {}};
    native_on.active = true;
    sm::AddonSettings data_on{"swofty.pirelli-rainbow-tyres", {}, {}, {}};
    data_on.active = true;
    // Toggling for next launch (enabled = 0) does not change the current session's active state.
    data_on.enabled = 0;
    sm::AddonSettings data_off{"swofty.disabled-pack", {}, {}, {}};
    data_off.active = false;
    data_off.enabled = 1;
    std::vector<sm::AddonSettings> addons = {native_on, data_on, data_off};

    CHECK(sm::addon_on(addons, "swofty.rnd-tyres-thermal"));
    CHECK(sm::addon_on(addons, "swofty.pirelli-rainbow-tyres"));
    CHECK(!sm::addon_on(addons, "swofty.disabled-pack"));
    CHECK(!sm::addon_on(addons, "swofty.unknown"));
    CHECK(!sm::addon_on(addons, ""));
}

static std::wstring ascii(const std::string &s) { return std::wstring(s.begin(), s.end()); }

static void plugin_owners()
{
    std::string id, file;
    CHECK(sm::plugin_place("addons/swofty.tt/swofty_tt.dll", id, file) && id == "swofty.tt" && file == "swofty_tt.dll");
    CHECK(sm::plugin_place("addons\\example.session\\bin\\session.dll", id, file) && id == "example.session" &&
          file == "session.dll");
    CHECK(sm::plugin_place("mods/old.addon/old.dll", id, file) && id == "old.addon" && file == "old.dll");
    for (const char *e : {"addons/straight.dll", "addons//x.dll", "addons/../x.dll", "addons/./x.dll", "addons/a/",
                          "plugins/a/b.dll", "swofty_tt.dll", ""})
        CHECK(!sm::plugin_place(e, id, file));

    std::vector<sm::AddonSettings> addons = {{"swofty.rnd", {L"rnd.dll"}, {}, {}}, {"swofty.data", {}, {}, {}}};
    json::Value list = value(R"(["addons/swofty.rnd/native/RND.dll", "addons/swofty.tt/swofty_tt.dll",
                                  "addons/example.session/session.dll", "addons/later.folder/swofty_tt.dll",
                                  "addons/flat.dll", 7])");
    std::vector<sm::Plugin> plugins = sm::placed_plugins(list, addons, ascii);
    CHECK(plugins.size() == 3);
    std::string plugin;
    CHECK(sm::dll_owner(addons, plugins, L"Rnd.DLL", plugin) == 0 && plugin.empty());
    CHECK(sm::dll_owner(addons, plugins, L"SWOFTY_TT.dll", plugin) == -1 && plugin == "swofty.tt");
    plugin.clear();
    CHECK(sm::dll_owner(addons, plugins, L"session.dll", plugin) == -1 && plugin == "example.session");
    plugin.clear();
    CHECK(sm::dll_owner(addons, plugins, L"flat.dll", plugin) == -1 && plugin.empty());
    CHECK(!sm::addon_on(addons, "swofty.tt"));
}

int main()
{
    json_text();
    requests();
    options();
    commands_and_memo();
    addon_enabled_queries();
    plugin_owners();
    if (g_fail) {
        std::printf("%d check(s) failed\n", g_fail);
        return 1;
    }
    std::printf("settings_logic: all checks passed\n");
    return 0;
}
