// Host unit test for the setup.layout registry's records (setup_layout_parse.hpp): the shipped example parses to its
// tab slots, rows and steps, a bad record is refused with a reason, and the layout a scope's facts select is the last
// whose within matches (owner, data_group, content).

#include "core/apply/content/setup_layout_parse.hpp"

#include <cstdio>
#include <fstream>
#include <sstream>
#include <string>

namespace c = swofty_core::apply::content;
namespace h = swofty_core::hooks;

static int fails = 0;
static void expect(bool ok, const std::string &what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    fails += !ok;
}

static swofty::json::Value read(const std::string &path)
{
    std::ifstream f(path, std::ios::binary);
    std::stringstream ss;
    ss << f.rdbuf();
    return swofty::json::parse(ss.str());
}

int main()
{
    const std::string dir = "../../packages/sdk/std/registries/setup.layout/examples/";
    auto doc = read(dir + "f1_1990_fuel.json");
    expect(doc.is_object() && doc["setup.layout"].is_object(), "the shipped example reads");
    c::ParsedLayout p;
    std::string why;
    bool ok = c::parse_setup_layout("f1_1990", doc["setup.layout"]["f1_1990"], p, &why);
    expect(ok, "the shipped example parses: " + why);
    expect(p.layout.sections.size() == 3 && p.layout.sections[0].tab == 1 && p.layout.sections[1].tab == 7 &&
               p.layout.sections[2].tab == 0,
           "tab names resolve to the game's slots");
    auto fuel = c::tab_indexes(p.layout, 0);
    expect(fuel.size() == 5 && fuel[0] == 26 && fuel[1] == 37 && fuel[4] == 40,
           "the fuel tab lists fuel load and sliders 37 to 40");
    auto swaps = c::cell_swaps(p.layout);
    int stepped = 0;
    for (const auto &s : swaps)
        stepped += s.steps == 20;
    expect(stepped == 4, "four rows carry 20 steps");
    expect(p.layout.sections[1].rows[0].min == 42.0f && p.layout.sections[1].rows[0].max == 40.0f,
           "a descending ballast row keeps its order");

    auto pu_doc = read(dir + "power_unit@1.1.json");
    c::ParsedLayout pu;
    ok = c::parse_setup_layout("power_unit", pu_doc["setup.layout"]["power_unit"], pu, &why);
    expect(ok && pu.layout.append, "the append example parses in append mode: " + why);
    const uint32_t tyres[] = {21, 22, 23, 24};
    auto kept = c::tab_rows(pu.layout, 6, tyres, 4);
    expect(kept.size() == 4 && kept[0] == 21 && kept[3] == 24, "append mode keeps a tab it has no section for");
    auto added = c::tab_rows(pu.layout, 7, nullptr, 0);
    expect(added.size() == 2 && added[0] == 37 && added[1] == 38, "append mode fills tab 7 when the game builds none");
    const uint32_t ballast[] = {25, 37};
    auto both = c::tab_rows(pu.layout, 7, ballast, 2);
    expect(both.size() == 3 && both[0] == 25 && both[1] == 37 && both[2] == 38,
           "append mode adds after the game's rows and never twice");
    const auto &engine = pu.layout.sections[0].rows[0], &ers = pu.layout.sections[0].rows[1];
    expect(c::controls_text(engine) && c::value_text(engine, 1, 3) == "Standard" && c::value_text(engine, 3, 3) == "Quali" &&
               c::value_text(ers, 1, 6) == "Balanced" && c::value_text(ers, 6, 6) == "Custom 2" &&
               c::range_text_of(engine, 3).empty(),
           "the power unit rows show their labels at each step and no range text");
    auto titles = c::title_overrides(pu.layout);
    expect(titles.size() == 1 && titles[0].key == "lng_cs_weight_distribution_title" && titles[0].text == "Power unit",
           "the section title goes on the tab's title key");
    expect(c::tab_rows(p.layout, 6, tyres, 4).empty(), "replace mode leaves a tab without a section empty");
    std::vector<c::ParsedLayout> modes{pu};
    for (const char *mode : {"f1", "f1_26", "swofty_f1", "classic", "f2"}) {
        h::Facts f;
        f.session.emplace();
        f.session->setup_mode = mode;
        bool want = std::string(mode) == "f1" || std::string(mode) == "f1_26";
        expect((c::pick_layout(modes, &f) == 0) == want,
               std::string("the setup_mode scope ") + (want ? "takes " : "skips ") + mode);
    }
    for (const char *mode : {"f1", "f1_26", "swofty_f1", "classic"}) {
        h::Facts f;
        f.game_setup_mode = mode;
        bool want = std::string(mode) == "f1" || std::string(mode) == "f1_26";
        expect((c::pick_layout(modes, &f) == 0) == want,
               std::string("the game's setup mode, with no content package, ") + (want ? "takes " : "skips ") + mode);
    }
    {
        h::Facts f;
        f.session.emplace();
        f.session->setup_mode = "swofty.f1-1990/f1_1990";
        f.game_setup_mode = "f1_26";
        expect(c::pick_layout(modes, &f) < 0 && h::setup_mode_of(f) == "swofty.f1-1990/f1_1990",
               "a content package's own setup mode wins over the game's");
    }
    auto untitled = swofty::json::parse(R"({"sections":[{"tab":1,"rows":[{"slider":"front_wing","name":"F"}]}]})");
    c::ParsedLayout u;
    expect(!c::parse_setup_layout("u", untitled, u, &why), "replace mode needs a section title");
    untitled["mode"] = swofty::json::Value("append");
    expect(c::parse_setup_layout("u", untitled, u, &why) && c::title_overrides(u.layout).empty(),
           "an append section without a title keeps the game's");

    for (const char *bad : {"tab-out-of-range", "tab-misspelt", "rows-empty", "row-without-name", "steps-zero", "no-sections",
                            "mode-unknown@1.1"}) {
        auto rec = read(dir + "must-fail/" + bad + ".json");
        c::ParsedLayout q;
        std::string reason;
        bool parsed = c::parse_setup_layout("x", rec["setup.layout"]["x"], q, &reason);
        expect(!parsed && !reason.empty(), std::string("must-fail ") + bad + " is refused: " + reason);
    }

    auto make = [](const char *id, const char *within) {
        auto rec = swofty::json::parse(
            std::string("{\"within\":") + within +
            ",\"sections\":[{\"tab\":1,\"title\":\"W\",\"rows\":[{\"slider\":\"front_wing\",\"name\":\"F\"}]}]}");
        c::ParsedLayout out;
        std::string reason;
        if (!c::parse_setup_layout(id, rec, out, &reason))
            std::printf("make %s: %s\n", id, reason.c_str());
        return out;
    };
    std::vector<c::ParsedLayout> all;
    all.push_back(c::ParsedLayout{});
    all.back() = make("everywhere", "null");
    all.push_back(make("owned", R"([{"owner":"swofty.f1-1990"}])"));
    all.push_back(make("career", R"([{"data_group":"f1_career_1990"}])"));

    h::Facts none;
    expect(c::pick_layout(all, &none) == 0, "a layout without within applies in a scope nothing else matches");
    h::Facts box;
    box.owners = {"swofty.f1-1990"};
    expect(c::pick_layout(all, &box) == 1, "the owner selector picks the addon's box");
    h::Facts career;
    career.owners = {"swofty.f1-1990"};
    career.career.emplace();
    career.career->data_group = "f1_career_1990";
    expect(c::pick_layout(all, &career) == 2, "the data_group selector picks the 1990 career, the last match winning");
    h::Facts other;
    other.owners = {"other.addon"};
    expect(c::pick_layout(all, &other) == 0, "another addon's session gets the unscoped layout only");
    all.erase(all.begin());
    expect(c::pick_layout(all, &other) == -1, "with no unscoped layout another addon's session keeps the game's screen");
    expect(c::pick_layout(all, nullptr) == -1, "no facts, no layout");

    if (fails) {
        std::printf("setup_layout_registry_test: %d failure(s)\n", fails);
        return 1;
    }
    std::printf("setup_layout_registry_test: ok\n");
    return 0;
}
