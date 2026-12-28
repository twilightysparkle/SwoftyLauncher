#include "core/hud/hud_font_atlas.hpp"
#include "core/hud/hud_ttf.hpp"
#include "core/hud/osd_editor_layouts.hpp"
#include "core/hud/osd_editor_live.hpp"
#include "core/hud/osd_editor_logic.hpp"
#include "core/hud/osd_editor_view.hpp"
#include "core/hud/slots_logic.hpp"
#include "lib/raster.hpp"

#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <map>
#include <fstream>
#include <memory>
#include <mutex>
#include <sstream>
#include <string>

namespace o = hud::osd;

static int failed = 0;
static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static bool near(float a, float b, float eps = 0.001f) { return std::fabs(a - b) <= eps; }

static o::Patch patch(uint8_t fields, float x, float y, bool enabled = true, float opacity = 1, float scale = 1)
{
    o::Patch p;
    p.fields = fields;
    p.p = {x, y, opacity, scale, enabled};
    return p;
}

static o::Places defaults()
{
    o::Places d;
    d["dial_f1"] = {1, -4, 1, 1, true};
    d["minimap"] = {-8, -4, 1, 1, true};
    d["speed_trap"] = {0, 3, 1, 1, false};
    return d;
}

static void keys()
{
    expect(o::element_key("race", "dial_f1") == 647083312u, "race + dial_f1 is the key in hud_customisation.xml");
    expect(o::element_key("qualifying", "minimap") == 1516591561u, "qualifying + minimap is the key in hud_customisation.xml");
    expect(o::element_key("time_trial", "dial_f1") == 1952319071u, "time_trial + dial_f1 is the key in hud_customisation.xml");
    expect(o::profile_of_key(647083312u, "dial_f1") == o::profile_of("race"), "a key maps back to its session layout");
    expect(o::profile_of_key(647083312u, "minimap") == -1, "a key under another component maps to no layout");
    expect(o::profile_of("practice") == 0 && o::profile_of("elimination") == 4 && o::profile_of("default") == -1,
           "profiles are the five session layouts");
    expect(o::after_prefix("lng_hud_component_pit_message", o::COMPONENT_LABEL) == "pit_message",
           "component label prefix strips");
    expect(o::after_prefix("lng_hud_layout_time_trial", o::LAYOUT_LABEL) == "time_trial", "layout label prefix strips");
    expect(o::after_prefix("hud_component_x", o::COMPONENT_LABEL).empty(), "a label without the prefix names nothing");
    expect(o::pretty("timing_pill_stack") == "Timing Pill Stack", "component names read as words");
    expect(o::pretty("swofty_my_addon_radio") == "Radio", "an addon slot reads as its slot name");
}

static void composition()
{
    o::Library lib;
    o::Preset a{"p1", "Low dials", {}}, b{"p2", "Minimal", {}};
    a.items["dial_f1"] = patch(o::POS, 1, -5);
    a.items["minimap"] = patch(o::POS, -9, -4.5f);
    b.items["dial_f1"] = patch(o::POS | o::SCALE, 2, -5, true, 1, 0.8f);
    b.items["speed_trap"] = patch(o::SHOWN, 0, 0, true);
    lib.presets = {a, b};
    int race = o::profile_of("race");
    lib.profiles[size_t(race)].layers = {{"p1", true}, {"p2", true}};

    o::Places c = o::compose(defaults(), lib, race);
    expect(near(c["dial_f1"].x, 2) && near(c["dial_f1"].scale, 0.8f), "the top preset overrides the one below it");
    expect(near(c["minimap"].x, -9), "a field only the lower preset sets shows through");
    expect(c["speed_trap"].enabled, "a preset can put an element on the HUD");
    expect(near(c["dial_f1"].opacity, 1), "a field no layer sets keeps the game default");

    lib.profiles[size_t(race)].layers[1].on = false;
    c = o::compose(defaults(), lib, race);
    expect(near(c["dial_f1"].x, 1) && near(c["dial_f1"].y, -5) && near(c["dial_f1"].scale, 1), "a layer turned off drops out");
    expect(!c["speed_trap"].enabled, "turning the layer off takes its element back off");
    lib.profiles[size_t(race)].layers[1].on = true;

    expect(o::move_layer(lib, race, 1, -1), "the top layer moves down");
    c = o::compose(defaults(), lib, race);
    expect(near(c["dial_f1"].x, 1) && near(c["dial_f1"].scale, 0.8f), "after the move the old bottom layer wins its fields");
    expect(!o::move_layer(lib, race, 0, -1), "the bottom layer cannot move further down");
    o::move_layer(lib, race, 0, 1);

    lib.profiles[size_t(race)].edits["minimap"] = patch(o::POS, -7, -3);
    c = o::compose(defaults(), lib, race);
    expect(near(c["minimap"].x, -7), "unsaved edits sit above every layer");
    expect(near(o::compose(defaults(), lib, race, false)["minimap"].x, -9), "composing without edits leaves them out");

    int practice = o::profile_of("practice");
    c = o::compose(defaults(), lib, practice);
    expect(near(c["dial_f1"].x, 1) && near(c["minimap"].x, -8), "another profile's stack does not touch this one");

    o::Places live = o::compose(defaults(), lib, race);
    live["dial_f1"].opacity = 0.5f;
    o::reconcile(lib, race, defaults(), live);
    const o::Patches &e = lib.profiles[size_t(race)].edits;
    expect(e.size() == 2 && e.count("dial_f1") && e.at("dial_f1").fields == o::OPACITY,
           "reconcile keeps only the changed fields");
    expect(e.count("minimap") && e.at("minimap").fields == o::POS, "reconcile keeps the earlier edit");
    expect(o::diff(live, o::compose(defaults(), lib, race)).empty(), "after reconcile the profile composes to the live places");

    std::string id = o::save_edits(lib, race, "Race preset");
    expect(!id.empty() && lib.profiles[size_t(race)].edits.empty(), "saving moves the edits into a preset");
    expect(lib.profiles[size_t(race)].layers.back().preset == id, "the new preset goes on top of the stack");
    expect(o::diff(live, o::compose(defaults(), lib, race)).empty(), "saving does not move anything");
    expect(o::find(lib, id)->name == "Race preset", "the preset takes the name asked for");
    lib.profiles[size_t(race)].edits["minimap"] = patch(o::POS, -6, -3);
    std::string id2 = o::save_edits(lib, race, "Race preset");
    expect(o::find(lib, id2)->name == "Race preset 2", "a taken name gets a number");
    expect(o::save_edits(lib, race, "x").empty(), "with no edits nothing is saved");

    expect(o::add_layer(lib, practice, "p2"), "a saved preset can go on another profile's stack");
    expect(!o::add_layer(lib, practice, "p2"), "a preset is on a stack once");
    expect(!o::add_layer(lib, practice, "nope"), "an unknown preset cannot be added");
    size_t presets = lib.presets.size();
    expect(o::remove_layer(lib, race, 1) && lib.presets.size() == presets, "a layer another stack uses keeps its preset");
    expect(o::remove_layer(lib, practice, 0), "removing the last use of a preset works");
    expect(lib.presets.size() == presets - 1 && !o::find(lib, "p2"), "and deletes that preset");
}

static void saved_base()
{
    int race = o::profile_of("race");
    o::Library lib;
    o::Places live = defaults();
    live["minimap"] = {5, 1, 1, 1, true};
    live["dial_f1"].scale = 1.0004f;
    o::Places base = o::base_of(defaults(), lib, race, live);
    o::reconcile(lib, race, base, live);
    expect(lib.profiles[size_t(race)].edits.empty(), "a saved HUD with no layers opens with no unsaved edits");
    expect(near(base["minimap"].x, 5) && near(base["minimap"].y, 1), "the saved placement becomes the base");
    expect(o::moved_from(base, defaults()) == 1, "float noise is not a saved change");
    expect(o::diff(live, o::compose(base, lib, race)).empty(), "the base composes to the live places");

    o::Preset a{"p1", "Map left", {}};
    a.items["minimap"] = patch(o::POS, -9, -4);
    a.items["dial_f1"] = patch(o::SCALE, 0, 0, true, 1, 1.2f);
    lib.presets = {a};
    lib.profiles[size_t(race)].layers = {{"p1", true}};
    live = o::compose(defaults(), lib, race);
    live["dial_f1"].x = 3;
    live["speed_trap"].enabled = true;
    base = o::base_of(defaults(), lib, race, live);
    o::reconcile(lib, race, base, live);
    expect(lib.profiles[size_t(race)].edits.empty(), "fields no layer sets open in the base, not as edits");
    expect(near(base["dial_f1"].x, 3) && near(base["dial_f1"].scale, 1) && base["speed_trap"].enabled,
           "the base takes only the fields the layers leave free");

    live["minimap"].x = -2;
    base = o::base_of(defaults(), lib, race, live);
    o::reconcile(lib, race, base, live);
    const o::Patches &e = lib.profiles[size_t(race)].edits;
    expect(e.size() == 1 && e.count("minimap") && e.at("minimap").fields == o::POS,
           "a map that contradicts a layer's field opens as an edit");
    expect(near(base["minimap"].x, -8), "a field a layer sets keeps the game default under it");

    lib.profiles[size_t(race)].edits.clear();
    lib.profiles[size_t(race)].layers[0].on = false;
    o::Places off = o::compose(base, lib, race);
    expect(near(off["dial_f1"].x, 3) && near(off["minimap"].x, -8),
           "turning a layer off falls back to the saved base, then the game default");
}

static void copying()
{
    o::Library lib;
    int race = o::profile_of("race"), practice = o::profile_of("practice");
    o::Preset a{"p1", "Wide", {}};
    a.items["minimap"] = patch(o::POS, -9.5f, -5);
    lib.presets = {a};
    lib.profiles[size_t(race)].layers = {{"p1", true}};
    lib.profiles[size_t(race)].edits["dial_f1"] = patch(o::SCALE, 0, 0, true, 1, 1.4f);
    o::Places race_defaults = defaults(), practice_defaults = defaults();
    practice_defaults["dial_f1"].x = 3;
    practice_defaults.erase("speed_trap");
    practice_defaults["practice_programme"] = {4, 4, 1, 1, true};
    o::Places from = o::compose(race_defaults, lib, race);
    o::copy_profile(lib, race, practice, from, practice_defaults);
    o::Places to = o::compose(practice_defaults, lib, practice);
    expect(lib.profiles[size_t(practice)].layers.size() == 1, "copying takes the layers");
    expect(o::same(to["dial_f1"], from["dial_f1"]) && o::same(to["minimap"], from["minimap"]),
           "copying makes every shared element compose like the source");
    expect(near(to["practice_programme"].x, 4), "an element only the target has keeps its place");
    expect(!to.count("speed_trap"), "an element only the source has is not added");
}

static void files()
{
    o::Library lib;
    o::Preset a{"p1", "Name \"quoted\"", {}};
    a.items["dial_f1"] = patch(o::POS | o::OPACITY, 1.25f, -4.5f, true, 0.4f);
    a.items["minimap"] = patch(o::SHOWN, 0, 0, false);
    lib.presets = {a};
    lib.next_id = 7;
    lib.profiles[2].layers = {{"p1", false}};
    lib.profiles[2].edits["minimap"] = patch(o::SCALE, 0, 0, true, 1, 1.5f);
    std::string text = o::to_json(lib);
    o::Library back;
    std::string why;
    expect(o::from_json(text, back, why), "the layer file reads back");
    expect(back.next_id == 7 && back.presets.size() == 1 && back.presets[0].name == "Name \"quoted\"", "presets round trip");
    const o::Patch &d = back.presets[0].items["dial_f1"];
    expect(d.fields == (o::POS | o::OPACITY) && near(d.p.x, 1.25f) && near(d.p.y, -4.5f) && near(d.p.opacity, 0.4f),
           "a patch keeps exactly its fields");
    expect(back.presets[0].items["minimap"].fields == o::SHOWN && !back.presets[0].items["minimap"].p.enabled,
           "visibility round trips");
    expect(back.profiles[2].layers.size() == 1 && !back.profiles[2].layers[0].on, "a layer that is off stays off");
    expect(near(back.profiles[2].edits["minimap"].p.scale, 1.5f), "edits round trip");
    expect(o::to_json(back) == text, "writing what was read gives the same file");

    expect(!o::from_json("[]", back, why), "a list is not a layer file");
    expect(!o::from_json("{\"schema\":2}", back, why) && why.find("schema") != std::string::npos, "another schema is refused");
    expect(
        o::from_json("{\"schema\":1,\"presets\":[{\"id\":\"a\",\"name\":\"A\",\"items\":{\"x\":{\"scale\":9,\"opacity\":-1}}},"
                     "{\"id\":\"a\",\"name\":\"dup\"}],\"profiles\":{\"race\":{\"layers\":[{\"preset\":\"a\"},{\"preset\":\"a\"},"
                     "{\"preset\":\"gone\"}]}}}",
                     back, why),
        "a hand-edited file reads");
    expect(back.presets.size() == 1 && near(back.presets[0].items["x"].p.scale, 2) &&
               near(back.presets[0].items["x"].p.opacity, 0),
           "duplicate presets drop and values clamp to the game's limits");
    expect(back.profiles[2].layers.size() == 1 && back.profiles[2].layers[0].on,
           "unknown and repeated layers drop; on defaults to true");
}

static void canvas()
{
    o::Canvas c{1920, 1080};
    o::Rect r = c.box(-9.6f, -5.4f, 9.6f, 5.4f);
    expect(near(r.x0, 0) && near(r.y0, 0) && near(r.x1, 1920) && near(r.y1, 1080), "the HUD scene fills the frame");
    r = c.box(0, 0, 1, 1);
    expect(near(r.x0, 960) && near(r.y0, 440) && near(r.x1, 1060) && near(r.y1, 540), "one unit is 100 px at 1080p and y is up");
    expect(near(c.to_ux(100), 1) && near(c.to_uy(100), -1), "pixel moves turn into unit moves");
    o::Canvas k{3840, 2160};
    expect(near(k.box(0, 0, 1, 1).w(), 200), "the mapping scales with the framebuffer");

    std::vector<o::Rect> boxes = {{0, 0, 500, 500}, {100, 100, 200, 200}, {0, 0, 0, 0}};
    expect(o::hit(boxes, 150, 150) == 1, "the smaller box inside a bigger one wins the click");
    expect(o::hit(boxes, 400, 400) == 0, "the bigger box takes clicks outside the smaller one");
    expect(o::hit(boxes, 900, 900) == -1, "a click on nothing hits nothing");

    o::Rect b{100, 100, 300, 200};
    expect(o::handle_at(b, 104, 97, 8) == o::Handle::tl && o::handle_at(b, 298, 203, 8) == o::Handle::br, "corners grab handles");
    expect(o::handle_at(b, 200, 150, 8) == o::Handle::none, "the middle is not a handle");
    expect(near(o::drag_scale(1, b, 300, 200, 400, 250), 2), "dragging a corner twice as far doubles the scale");
    expect(near(o::drag_scale(1, b, 300, 200, 1000, 900), 2) && near(o::drag_scale(1, b, 300, 200, 200, 150), 0.5f),
           "the scale stays within the game's 0.5 to 2");

    o::Snap s = o::snap({700, 300, 800, 400}, {}, c, 8);
    expect(near(s.dx, 0) && near(s.dy, 0) && s.guides.empty(), "a box far from every line does not snap");
    s = o::snap({905, 300, 1013, 400}, {}, c, 8);
    expect(near(s.dx, 1) && s.guides.size() == 1 && s.guides[0].vertical && near(s.guides[0].at, 960),
           "a centre near the middle snaps to it");
    s = o::snap({500, 197, 600, 297}, {{100, 100, 400, 200}}, c, 8);
    expect(near(s.dy, 3) && !s.guides.empty() && !s.guides.back().vertical, "a top edge near another box's bottom snaps to it");

    size_t first = 0, count = 0;
    o::visible_rows(100, 40, 400, 85, first, count);
    expect(first == 2 && count == 11, "a scrolled list draws only its visible rows");
    o::visible_rows(3, 40, 400, 500, first, count);
    expect(first == 0 && count == 3, "a short list ignores the scroll");
}

static void fonts()
{
    std::string ttf("\x00\x01\x00\x00\x00\x04\x00\x40\x00\x02\x00\x00", 12);
    for (int t = 0; t < 4; t++) {
        char rec[16] = {'t', 'a', 'b', char('0' + t), 0, 0, 0, 0, 0, 0, 0, 76, 0, 0, 0, 4};
        ttf.append(rec, 16);
    }
    ttf.append(std::string(4, 'x'));
    std::string font = std::string("header....\x50\x00", 12);
    uint32_t len = uint32_t(ttf.size());
    font.append(reinterpret_cast<const char *>(&len), 4);
    font += ttf;
    font += std::string(32, '\xcd');
    expect(o::embedded_ttf(font) == ttf, "the TrueType inside a game font is carved out by its length");
    expect(o::embedded_ttf(std::string(64, '\0')).empty(), "bytes without a font give nothing");
    std::string bad = font;
    bad[12] = char(0xff);
    expect(o::embedded_ttf(bad).empty(), "a length past the end gives nothing");
}

struct FakeEnv final : o::view::Env {
    std::vector<o::Cmd> cmds;
    bool focused = false;
    void push(const o::Cmd &c) override { cmds.push_back(c); }
    void focus(bool on) override { focused = on; }
    size_t count(o::Op op) const
    {
        size_t n = 0;
        for (const o::Cmd &c : cmds)
            n += c.op == op;
        return n;
    }
    const o::Cmd *last(o::Op op) const
    {
        for (size_t i = cmds.size(); i-- > 0;)
            if (cmds[i].op == op)
                return &cmds[i];
        return nullptr;
    }
};

static o::Item element(const char *comp, bool on, float x0, float y0, float x1, float y1)
{
    o::Item it;
    it.comp = comp;
    it.label = o::pretty(comp);
    it.key = o::element_key("race", comp);
    it.place.enabled = on;
    it.editable = true;
    it.has_box = true;
    it.box[0] = x0;
    it.box[1] = y0;
    it.box[2] = x1;
    it.box[3] = y1;
    return it;
}

static o::Item from(const char *id, const char *name, o::Item it)
{
    it.source = {id, name};
    it.label = o::pretty(hud::slots::slot_of(it.comp, id));
    return it;
}

static o::Model race_model()
{
    o::Model m;
    m.open = true;
    m.profile = o::profile_of("race");
    m.layout = 0;
    m.layout_of = {2, 1, 0, 3, 4};
    m.items = {element("dial_f1", true, -1.6f, -5.3f, 1.6f, -3.3f),
               element("minimap", true, -6.0f, -5.2f, -3.2f, -2.4f),
               element("lap_counter", true, -9.4f, 3.0f, -6.3f, 5.2f),
               element("timing_tower", true, -9.4f, -1.4f, -6.3f, 2.8f),
               element("pit_window", true, 2.6f, -2.5f, 5.4f, 0.0f),
               element("sector_timing", true, 5.6f, 3.4f, 9.4f, 5.2f),
               element("speed_trap", false, 0, 0, 1, 1),
               element("strategy_data", false, 0, 0, 1, 1),
               element("track_acclimatisation", false, 0, 0, 1, 1)};
    m.lib.presets = {{"p1", "Low dials", {}}, {"p2", "Minimal", {}}, {"p3", "Practice wide", {}}};
    m.lib.profiles[size_t(m.profile)].layers = {{"p1", true}, {"p2", false}};
    m.lib.profiles[size_t(m.profile)].edits["minimap"] = patch(o::POS, -8, -4);
    m.lib.profiles[size_t(m.profile)].edits["dial_f1"] = patch(o::SCALE, 0, 0, true, 1, 1.1f);
    m.lib_serial = 1;
    return m;
}

struct Driver {
    o::view::Ui ui;
    FakeEnv env;
    hud::drawlist::Frame f;
    hud::input::Snapshot in;
    uint64_t now = 1000;
    hud::drawlist::Face *display = nullptr, *bold = nullptr;

    void step(o::Model m)
    {
        in.pressed = in.released = 0;
        in.wheel = 0;
        std::memset(in.keys_pressed, 0, sizeof in.keys_pressed);
        frame(std::move(m));
    }
    void frame(o::Model m)
    {
        ui.m = std::move(m);
        hud::drawlist::begin(f, 1920, 1080);
        o::view::frame(ui, env, f, in, now, display, bold);
        now += 16;
        in.chars.clear();
    }
    const o::Rect *target(const std::string &name) const
    {
        for (const auto &h : ui.hits)
            if (h.name == name)
                return &h.r;
        return nullptr;
    }
    void move(float x, float y, const o::Model &m)
    {
        in.x = x;
        in.y = y;
        step(m);
    }
    void down(float x, float y, const o::Model &m)
    {
        in.x = x;
        in.y = y;
        in.buttons |= SWOFTY_MOUSE_LEFT;
        in.pressed = SWOFTY_MOUSE_LEFT;
        in.released = 0;
        in.wheel = 0;
        frame(m);
    }
    void up(float x, float y, const o::Model &m)
    {
        in.x = x;
        in.y = y;
        in.buttons &= ~uint32_t(SWOFTY_MOUSE_LEFT);
        in.released = SWOFTY_MOUSE_LEFT;
        in.pressed = 0;
        frame(m);
    }
    void click(const std::string &name, const o::Model &m)
    {
        const o::Rect *r = target(name);
        if (!r)
            return;
        float x = r->cx(), y = r->cy();
        move(x, y, m);
        down(x, y, m);
        up(x, y, m);
    }
    void key(uint32_t vk, const o::Model &m)
    {
        hud::input::set_bit(in.keys_pressed, vk, true);
        hud::input::set_bit(in.keys_down, vk, true);
        in.pressed = in.released = 0;
        frame(m);
        hud::input::set_bit(in.keys_pressed, vk, false);
        hud::input::set_bit(in.keys_down, vk, false);
    }
};

static void ui_interaction()
{
    o::Model m = race_model();
    Driver d;
    d.move(960, 600, m);
    expect(d.target("tab.race") && d.target("tab.practice") && d.target("toolbox.speed_trap") && d.target("element.dial_f1"),
           "the editor draws tabs, toolbox rows and element boxes");
    expect(!d.target("toolbox.dial_f1"), "an element on the HUD is not in the toolbox");
    expect(d.target("layer.0.eye") && d.target("layer.1.eye") && d.target("layer.base") && d.target("edits.save"),
           "the layers panel lists both presets, the game default and the unsaved edits");

    d.click("tab.practice", m);
    const o::Cmd *c = d.env.last(o::Op::profile);
    expect(c && c->a == o::profile_of("practice"), "clicking a session tab asks for that profile");
    d.click("tab.race", m);
    expect(d.env.count(o::Op::profile) == 1, "clicking the active tab does nothing");

    o::Rect dial = *d.target("element.dial_f1");
    d.move(dial.cx(), dial.cy(), m);
    d.down(dial.cx(), dial.cy(), m);
    expect(d.ui.selected == "dial_f1", "pressing on an element selects it");
    hud::input::set_bit(d.in.keys_down, o::view::K_ALT, true);
    d.move(dial.cx() + 50, dial.cy() - 100, m);
    d.move(dial.cx() + 100, dial.cy() - 200, m);
    d.up(dial.cx() + 100, dial.cy() - 200, m);
    hud::input::set_bit(d.in.keys_down, o::view::K_ALT, false);
    c = d.env.last(o::Op::place);
    expect(c && c->comp == "dial_f1" && c->patch.fields == o::POS, "dragging an element sends its new position");
    expect(c && near(c->patch.p.x, 1.0f, 0.01f) && near(c->patch.p.y, 2.0f, 0.01f), "100 px right and 200 px up is +1, +2 units");
    expect(d.ui.drag == o::view::Drag::none, "releasing ends the drag");

    size_t places = d.env.count(o::Op::place);
    dial = *d.target("element.dial_f1");
    d.move(dial.cx(), dial.cy(), m);
    d.down(dial.cx(), dial.cy(), m);
    d.move(dial.cx() + 963 - dial.cx() + 0.5f, dial.cy() - 30, m);
    c = d.env.last(o::Op::place);
    expect(c && near(c->patch.p.x, (960 - dial.cx()) / 100, 0.02f), "a centre close to the middle snaps to it");
    expect(!d.ui.guides.empty() && d.ui.guides[0].vertical, "a snapping guide shows while it snaps");
    d.up(dial.cx() + 963 - dial.cx() + 0.5f, dial.cy() - 30, m);
    expect(d.env.count(o::Op::place) > places, "the snapped move was sent");

    o::Rect row = *d.target("toolbox.speed_trap");
    d.move(row.cx(), row.cy(), m);
    d.down(row.cx(), row.cy(), m);
    expect(d.ui.drag == o::view::Drag::toolbox, "pressing a toolbox row starts dragging it");
    d.move(800, 500, m);
    d.move(760, 440, m);
    d.up(760, 440, m);
    c = d.env.last(o::Op::show_at);
    expect(c && c->comp == "speed_trap" && near(c->x, -2, 0.01f) && near(c->y, 1, 0.01f),
           "dropping it on the HUD places it there");
    expect(d.ui.selected == "speed_trap", "the placed element is selected");

    row = *d.target("toolbox.strategy_data");
    d.move(row.cx(), row.cy(), m);
    d.down(row.cx(), row.cy(), m);
    d.move(row.cx() + 40, row.cy() + 10, m);
    size_t shows = d.env.count(o::Op::show_at);
    d.up(row.cx() + 40, row.cy() + 10, m);
    expect(d.env.count(o::Op::show_at) == shows, "dropping a row back on the toolbox places nothing");

    o::Rect mm = *d.target("element.minimap");
    d.move(mm.cx(), mm.cy(), m);
    d.down(mm.cx(), mm.cy(), m);
    d.move(mm.cx() + 20, mm.cy() - 20, m);
    o::Rect panel = *d.target("panel.toolbox");
    d.move(panel.cx(), panel.cy(), m);
    d.up(panel.cx(), panel.cy(), m);
    c = d.env.last(o::Op::place);
    expect(c && c->comp == "minimap" && (c->patch.fields & o::SHOWN) && !c->patch.p.enabled,
           "dragging an element onto the toolbox takes it off the HUD");

    dial = *d.target("element.dial_f1");
    d.click("element.dial_f1", m);
    d.key(o::view::K_DELETE, m);
    c = d.env.last(o::Op::place);
    expect(c && c->comp == "dial_f1" && c->patch.fields == o::SHOWN && !c->patch.p.enabled,
           "Delete takes the selected element off");

    d.click("element.pit_window", m);
    d.in.wheel = 1;
    d.frame(m);
    d.in.wheel = 0;
    c = d.env.last(o::Op::place);
    expect(c && c->comp == "pit_window" && c->patch.fields == o::SCALE && near(c->patch.p.scale, 1.05f),
           "the wheel scales the selection");
    hud::input::set_bit(d.in.keys_down, o::view::K_SHIFT, true);
    d.in.wheel = -2;
    d.frame(m);
    d.in.wheel = 0;
    hud::input::set_bit(d.in.keys_down, o::view::K_SHIFT, false);
    c = d.env.last(o::Op::place);
    expect(c && c->patch.fields == o::OPACITY && near(c->patch.p.opacity, 0.9f), "Shift and the wheel change its opacity");

    o::Rect pw = *d.target("element.pit_window");
    const o::Rect *br = d.target("handle.br");
    expect(br != nullptr, "the selection has corner handles");
    if (br) {
        float hx = br->cx(), hy = br->cy();
        d.move(hx, hy, m);
        d.down(hx, hy, m);
        expect(d.ui.drag == o::view::Drag::scale, "pressing a corner starts a resize");
        float cx = pw.cx(), cy = pw.cy();
        d.move(cx + (hx - cx) * 1.5f, cy + (hy - cy) * 1.5f, m);
        c = d.env.last(o::Op::place);
        expect(c && c->patch.fields == o::SCALE && near(c->patch.p.scale, 1.5f, 0.02f), "pulling the corner out scales up");
        d.up(cx + (hx - cx) * 1.5f, cy + (hy - cy) * 1.5f, m);
    }

    const o::Rect *op = d.target("slider.opacity");
    expect(op != nullptr, "the inspector shows an opacity slider for the selection");
    if (op) {
        d.move(op->x0 + op->w() * 0.25f, op->cy(), m);
        d.down(op->x0 + op->w() * 0.25f, op->cy(), m);
        d.move(op->x0 + op->w() * 0.25f, op->cy(), m);
        d.up(op->x0 + op->w() * 0.25f, op->cy(), m);
        c = d.env.last(o::Op::place);
        expect(c && c->patch.fields == o::OPACITY && near(c->patch.p.opacity, 0.25f, 0.02f), "the slider sets the opacity");
    }

    d.click("layer.1.eye", m);
    c = d.env.last(o::Op::toggle_layer);
    expect(c && c->a == 1, "the eye toggles that layer");
    d.click("layer.0.up", m);
    c = d.env.last(o::Op::move_layer);
    expect(c && c->a == 0 && c->b == 1, "the up arrow moves a layer up");
    d.click("layer.1.delete", m);
    c = d.env.last(o::Op::remove_layer);
    expect(c && c->a == 1, "the cross removes that layer");
    d.click("edits.save", m);
    c = d.env.last(o::Op::save_edits);
    expect(c && c->text == "Race preset", "Save as preset names the preset after the session");
    d.click("edits.clear", m);
    expect(d.env.count(o::Op::clear_edits) == 1, "Discard drops the unsaved edits");

    d.click("button.copy", m);
    expect(d.target("menu.copy.practice") && !d.target("menu.copy.race"), "Copy from lists the other sessions");
    d.click("menu.copy.practice", m);
    c = d.env.last(o::Op::copy_from);
    expect(c && c->a == o::profile_of("practice"), "choosing one copies it");
    expect(!d.target("menu.copy.practice") || d.ui.menu == o::view::Ui::Menu::none, "the menu closes");

    d.click("button.add", m);
    expect(d.target("menu.add.p3") && !d.target("menu.add.p1"), "Add preset lists the presets not on this stack");
    d.click("menu.add.p3", m);
    c = d.env.last(o::Op::add_layer);
    expect(c && c->text == "p3", "choosing one adds it");

    d.click("layer.0.rename", m);
    expect(d.ui.renaming && d.env.focused, "the pencil opens a name field that takes the keyboard");
    for (int i = 0; i < 9; i++)
        d.key(o::view::K_BACKSPACE, m);
    d.in.chars = {'W', 'e', 't'};
    d.frame(m);
    d.key(o::view::K_ENTER, m);
    c = d.env.last(o::Op::rename);
    expect(c && c->comp == "p1" && c->text == "Wet", "typing a name and Enter renames the preset");
    expect(!d.ui.renaming && !d.env.focused, "the keyboard goes back to the game");

    d.click("toggle.toolbox", m);
    expect(!d.ui.left_open && !d.target("toolbox.speed_trap"), "the toolbox folds away");
    d.click("toggle.toolbox", m);
    expect(d.ui.left_open, "and opens again");

    expect(d.target("button.undo") && d.target("button.redo"), "the tab bar has undo and redo buttons");
    size_t undos = d.env.count(o::Op::undo), redos = d.env.count(o::Op::redo);
    d.click("button.undo", m);
    hud::input::set_bit(d.in.keys_down, o::view::K_CONTROL, true);
    d.key(o::view::K_Z, m);
    hud::input::set_bit(d.in.keys_down, o::view::K_CONTROL, false);
    expect(d.env.count(o::Op::undo) == undos, "with nothing to undo, the button and Ctrl+Z do nothing");
    m.undo = 2;
    m.redo = 1;
    d.click("button.undo", m);
    expect(d.env.count(o::Op::undo) == undos + 1, "the undo button undoes");
    d.click("button.redo", m);
    expect(d.env.count(o::Op::redo) == redos + 1, "the redo button redoes");
    hud::input::set_bit(d.in.keys_down, o::view::K_CONTROL, true);
    d.key(o::view::K_Z, m);
    expect(d.env.count(o::Op::undo) == undos + 2, "Ctrl+Z undoes");
    d.key(o::view::K_Y, m);
    expect(d.env.count(o::Op::redo) == redos + 2, "Ctrl+Y redoes");
    hud::input::set_bit(d.in.keys_down, o::view::K_SHIFT, true);
    d.key(o::view::K_Z, m);
    hud::input::set_bit(d.in.keys_down, o::view::K_SHIFT, false);
    expect(d.env.count(o::Op::redo) == redos + 3 && d.env.count(o::Op::undo) == undos + 2, "Ctrl+Shift+Z redoes");
    hud::input::set_bit(d.in.keys_down, o::view::K_CONTROL, false);
    d.key(o::view::K_Z, m);
    expect(d.env.count(o::Op::undo) == undos + 2, "Z alone does nothing");
    d.click("layer.0.rename", m);
    hud::input::set_bit(d.in.keys_down, o::view::K_CONTROL, true);
    d.key(o::view::K_Z, m);
    hud::input::set_bit(d.in.keys_down, o::view::K_CONTROL, false);
    expect(d.env.count(o::Op::undo) == undos + 2, "Ctrl+Z in a name field leaves the history alone");
    d.key(o::view::K_ESCAPE, m);
}

// The flow's bookkeeping over a Library, for the scripted run: places become edits, and step, undo and redo go
// through the History as the flow sends them.
struct FakeFlow {
    o::Library lib;
    o::History h;
    int profile = 0;

    void run(const std::vector<o::Cmd> &cmds)
    {
        for (const o::Cmd &c : cmds) {
            if (c.op == o::Op::step) {
                if (c.a)
                    h.begin(lib, profile);
                else
                    h.end_all(lib);
                continue;
            }
            if (c.op == o::Op::undo || c.op == o::Op::redo) {
                c.op == o::Op::undo ? h.undo(lib, profile) : h.redo(lib, profile);
                continue;
            }
            bool tracked = c.op != o::Op::profile && !h.in_gesture(profile);
            o::Snapshot before = o::snapshot_of(lib, profile);
            if (c.op == o::Op::place)
                o::merge(lib.profiles[size_t(profile)].edits[c.comp], c.patch);
            else if (c.op == o::Op::profile)
                profile = c.a;
            else if (c.op == o::Op::hide)
                o::set_hidden(lib, profile, c.comp, c.a != 0);
            if (tracked)
                h.change(profile, std::move(before), o::snapshot_of(lib, profile));
        }
    }
    o::Model model(o::Model m) const
    {
        m.profile = profile;
        m.undo = h.undo_count(profile);
        m.redo = h.redo_count(profile);
        for (o::Item &it : m.items) {
            auto e = lib.profiles[size_t(profile)].edits.find(it.comp);
            if (e != lib.profiles[size_t(profile)].edits.end())
                o::apply(it.place, e->second);
            it.hidden = o::is_hidden(lib, profile, it.comp);
        }
        m.lib = lib;
        return m;
    }
};

static void scripted_undo()
{
    o::Model base = race_model();
    base.lib = {};
    FakeFlow fl;
    fl.profile = base.profile;
    Driver d;
    size_t seen = 0;
    auto sync = [&] {
        std::vector<o::Cmd> fresh(d.env.cmds.begin() + long(seen), d.env.cmds.end());
        seen = d.env.cmds.size();
        fl.run(fresh);
        return fl.model(base);
    };
    o::Model m = sync();
    d.move(960, 600, m);
    o::Rect dial = *d.target("element.dial_f1");
    hud::input::set_bit(d.in.keys_down, o::view::K_ALT, true);
    d.move(dial.cx(), dial.cy(), m);
    d.down(dial.cx(), dial.cy(), m);
    for (int i = 1; i <= 6; i++) {
        d.move(dial.cx() + 20.0f * float(i), dial.cy(), m);
        m = sync();
    }
    d.up(dial.cx() + 120, dial.cy(), m);
    hud::input::set_bit(d.in.keys_down, o::view::K_ALT, false);
    m = sync();
    expect(d.env.count(o::Op::step) == 2 && d.env.count(o::Op::place) >= 6, "a drag sends one step around its moves");
    expect(m.undo == 1, "the drag is one undo step");
    const o::Item *it = o::view::item(m, "dial_f1");
    expect(it && near(it->place.x, 1.2f, 0.02f), "the dial moved 120 px");

    d.click("element.dial_f1", m);
    d.key(o::view::K_DELETE, m);
    m = sync();
    it = o::view::item(m, "dial_f1");
    expect(m.undo == 2 && it && !it->place.enabled, "Delete is a second step");

    hud::input::set_bit(d.in.keys_down, o::view::K_CONTROL, true);
    d.key(o::view::K_Z, m);
    m = sync();
    it = o::view::item(m, "dial_f1");
    expect(it && it->place.enabled && near(it->place.x, 1.2f, 0.02f) && m.undo == 1 && m.redo == 1,
           "Ctrl+Z puts the dial back on the HUD where the drag left it");
    d.key(o::view::K_Z, m);
    m = sync();
    it = o::view::item(m, "dial_f1");
    expect(it && near(it->place.x, 0, 0.02f) && m.undo == 0 && m.redo == 2, "Ctrl+Z again undoes the whole drag");

    d.click("tab.practice", m);
    m = sync();
    expect(m.profile == o::profile_of("practice") && m.undo == 0 && m.redo == 0, "Practice has a history of its own");
    d.click("tab.race", m);
    m = sync();
    expect(m.redo == 2, "and Race keeps its own");
    d.key(o::view::K_Y, m);
    m = sync();
    d.key(o::view::K_Y, m);
    m = sync();
    hud::input::set_bit(d.in.keys_down, o::view::K_CONTROL, false);
    it = o::view::item(m, "dial_f1");
    expect(it && !it->place.enabled && m.undo == 2 && m.redo == 0, "Ctrl+Y twice redoes the drag and the Delete");
}

// Goals and Development Boosts: one panel in the editor, an entry for the group and one per element in the game's map.
static void linked_panels()
{
    int practice = o::profile_of("practice");
    const uint32_t group = o::element_key("practice", "favourite_goals"),
                   boosts = o::element_key("practice", "practice_notifications"),
                   goals = o::element_key("practice", "story_objective"), map = o::element_key("practice", "minimap");
    std::vector<o::ElementKey> elems = {{group, "favourite_goals", practice},
                                        {boosts, "practice_notifications", practice},
                                        {goals, "story_objective", practice},
                                        {map, "minimap", practice}};
    o::Links links = o::links_of({{group, {boosts, goals}}, {99, {map}}}, elems);
    expect(links.follows(boosts) && links.follows(goals) && !links.follows(group) && !links.follows(map),
           "linked: only the elements of a group the editor knows follow it");

    std::map<uint32_t, o::Place> defs = {{group, {0.4f, 0.2f, 1, 1, true}},
                                         {boosts, {0.4f, 0.2f, 1, 1, true}},
                                         {goals, {0.4f, -1.8f, 1, 1, true}},
                                         {map, {-8, -4, 1, 1, true}}};
    auto live = defs;
    auto in = [](const std::map<uint32_t, o::Place> &m) {
        return [&m](uint32_t k, o::Place &out) {
            auto it = m.find(k);
            if (it == m.end())
                return false;
            out = it->second;
            return true;
        };
    };
    auto place = [&](uint32_t key, o::Place p, const std::map<uint32_t, o::Place> &from) {
        o::Place was = live[key];
        live[key] = p;
        for (const auto &[k, to] : o::linked_places(links, key, was, p, in(live), in(from)))
            live[k] = to;
    };
    place(group, {5.4f, 3.2f, 0.5f, 1.5f, false}, defs);
    expect(near(live[boosts].x, 5.4f) && near(live[boosts].y, 3.2f) && near(live[goals].x, 5.4f) && near(live[goals].y, 1.2f),
           "linked: moving the panel moves each element in it by the same distance");
    expect(near(live[boosts].scale, 1.5f) && near(live[goals].scale, 1.5f) && near(live[goals].opacity, 0.5f) &&
               !live[boosts].enabled && !live[goals].enabled,
           "linked: they take its size, opacity and visibility");
    expect(near(live[map].x, -8) && near(live[map].scale, 1), "linked: no other element changes");
    place(group, defs[group], defs);
    expect(o::same(live[boosts], defs[boosts]) && o::same(live[goals], defs[goals]),
           "linked: putting the panel back puts each element back to its own default");

    live[group] = {5.4f, 3.2f, 1, 1.5f, true};
    place(group, {5.5f, 3.2f, 1, 1.5f, true}, defs);
    expect(near(live[boosts].x, 5.5f) && near(live[boosts].y, 3.2f) && near(live[boosts].scale, 1.5f),
           "linked: an element a saved file left behind joins the panel on its next move");

    live = defs;
    live[boosts] = {-3, 2, 0.8f, 1.2f, true};
    place(group, {1.4f, 0.2f, 1, 1, true}, defs);
    expect(near(live[boosts].x, -2) && near(live[boosts].y, 2) && near(live[boosts].scale, 1.2f) &&
               near(live[boosts].opacity, 0.8f),
           "linked: an element saved at a place of its own keeps it and moves along from there");
    for (int i = 1; i <= 100; i++)
        place(group, {1.4f, 0.2f, 1, 1 + 0.001f * float(i), true}, defs);
    expect(near(live[boosts].scale, 1.1f) && near(live[goals].scale, 1.1f), "linked: a slow drag of the size reaches them");

    live = defs;
    place(group, {1.4f, 0.2f, 1, 1, true}, {});
    expect(near(live[boosts].x, 1.4f) && near(live[goals].y, -1.8f),
           "linked: without defaults they move by what the panel moved");

    o::Library lib;
    o::set_hidden(lib, practice, "favourite_goals", true);
    expect(o::hidden_keys(lib, elems, links).stock.size() == 3, "linked: hiding the panel hides what is in it");
    lib.hidden = {};
    o::set_hidden(lib, practice, "practice_notifications", true);
    expect(o::hidden_keys(lib, elems, links).empty(), "linked: an element without a row of its own can't stay hidden");
}

static void hidden_logic()
{
    int race = o::profile_of("race"), practice = o::profile_of("practice");
    o::Library lib;
    expect(o::set_hidden(lib, race, "minimap", true) && o::is_hidden(lib, race, "minimap"), "an element can be hidden on a tab");
    expect(!o::set_hidden(lib, race, "minimap", true), "hiding it again changes nothing");
    expect(!o::is_hidden(lib, practice, "minimap"), "hiding is per session tab");
    expect(!o::set_hidden(lib, -1, "minimap", true) && !o::set_hidden(lib, race, "", true), "no tab or no element hides nothing");

    lib.profiles[size_t(race)].edits["dial_f1"] = patch(o::POS, 1, 1);
    o::Snapshot before = o::snapshot_of(lib, race);
    o::set_hidden(lib, race, "dial_f1", true);
    expect(o::same(before, o::snapshot_of(lib, race)), "hiding is not an undo step");
    o::restore(lib, race, before);
    expect(o::is_hidden(lib, race, "dial_f1"), "undo leaves hidden elements hidden");
    std::string id = o::save_edits(lib, race, "Race");
    expect(!id.empty() && !o::find(lib, id)->items.count("minimap"), "a hidden element does not go into a preset");

    o::Library back;
    std::string why;
    expect(o::from_json(o::to_json(lib), back, why) && back.hidden[size_t(race)] == lib.hidden[size_t(race)] &&
               back.hidden[size_t(practice)].empty(),
           "hidden elements are kept in the layer file between openings");

    o::set_hidden(lib, race, "swofty_fbo_pit_box", true);
    std::vector<o::ElementKey> elems = {{o::element_key("race", "minimap"), "minimap", race},
                                        {o::element_key("race", "dial_f1"), "dial_f1", race},
                                        {o::element_key("practice", "minimap"), "minimap", practice},
                                        {o::element_key("race", "swofty_fbo_pit_box"), "swofty_fbo_pit_box", race}};
    o::HiddenKeys k = o::hidden_keys(lib, elems);
    expect(k.stock.size() == 2 && std::is_sorted(k.stock.begin(), k.stock.end()) &&
               std::count(k.stock.begin(), k.stock.end(), o::element_key("race", "minimap")) == 1,
           "the hidden stock elements of each tab are masked by key");
    expect(k.slots == std::vector<uint32_t>{o::element_key("race", "swofty_fbo_pit_box")},
           "a hidden addon slot is told to the addon, not masked");
    o::set_hidden(lib, race, "minimap", false);
    o::set_hidden(lib, race, "dial_f1", false);
    o::set_hidden(lib, race, "swofty_fbo_pit_box", false);
    expect(o::hidden_keys(lib, elems).empty(), "showing them again masks nothing");
}

static void scripted_hide()
{
    o::Model base = race_model();
    base.lib = {};
    FakeFlow fl;
    fl.profile = base.profile;
    Driver d;
    size_t seen = 0;
    auto sync = [&] {
        std::vector<o::Cmd> fresh(d.env.cmds.begin() + long(seen), d.env.cmds.end());
        seen = d.env.cmds.size();
        fl.run(fresh);
        return fl.model(base);
    };
    o::Model m = sync();
    d.move(960, 600, m);
    expect(!d.target("hidden.dial_f1") && d.target("list.dial_f1"),
           "with nothing hidden every element on the HUD is a plain row");
    d.click("element.dial_f1", m);
    m = sync();
    const o::Rect *eye = d.target("hide.dial_f1");
    const o::Rect *box = d.target("element.dial_f1");
    expect(eye && box && eye->x1 <= box->x1 && eye->x0 > box->cx() && eye->y0 >= box->y0 && eye->y1 < box->cy(),
           "the selected element has an eye inside the top right of its box");
    o::view::Ui small;
    o::Rect tiny = o::view::eye_rect(small, o::Rect{100, 100, 140, 120});
    expect(tiny.x0 > 140 && tiny.y0 == 100, "a box too small for it has the eye just right of its top right corner");
    d.click("hide.dial_f1", m);
    m = sync();
    const o::Item *it = o::view::item(m, "dial_f1");
    expect(it && it->hidden && it->place.enabled && d.ui.selected.empty(), "clicking the eye hides the element, still placed");
    expect(m.undo == 0 && m.lib.profiles[size_t(m.profile)].edits.empty(), "hiding is neither an edit nor an undo step");
    d.move(960, 600, m);
    expect(!d.target("element.dial_f1") && !d.target("hide.dial_f1"), "a hidden element leaves the canvas");
    expect(d.target("hidden.dial_f1") && !d.target("list.dial_f1") && !d.target("toolbox.dial_f1"),
           "its row in the layers says it is hidden, not off the HUD");

    o::Rect map = *d.target("element.minimap");
    hud::input::set_bit(d.in.keys_down, o::view::K_ALT, true);
    d.move(map.cx(), map.cy(), m);
    d.down(map.cx(), map.cy(), m);
    for (int i = 1; i <= 3; i++) {
        d.move(map.cx() + 20.0f * float(i), map.cy(), m);
        m = sync();
    }
    d.up(map.cx() + 60, map.cy(), m);
    hud::input::set_bit(d.in.keys_down, o::view::K_ALT, false);
    m = sync();
    expect(m.undo == 1, "the element under it can be worked on");
    hud::input::set_bit(d.in.keys_down, o::view::K_CONTROL, true);
    d.key(o::view::K_Z, m);
    hud::input::set_bit(d.in.keys_down, o::view::K_CONTROL, false);
    m = sync();
    it = o::view::item(m, "dial_f1");
    expect(m.undo == 0 && it && it->hidden, "undo takes back the move and leaves the element hidden");

    d.click("hidden.dial_f1", m);
    m = sync();
    it = o::view::item(m, "dial_f1");
    expect(it && !it->hidden && it->place.enabled, "clicking its row shows it again");
    d.move(960, 600, m);
    expect(d.target("element.dial_f1") && d.target("list.dial_f1") && !d.target("hidden.dial_f1") && d.ui.selected == "dial_f1",
           "it is back on the canvas, selected, and its row is a plain one again");
}

static o::Model addon_model()
{
    o::Model m = race_model();
    const char *fbo = "swofty.f1-broadcast-overlay", *fbo_name = "F1 Broadcast Overlay";
    m.items.push_back(
        from(fbo, fbo_name, element("swofty_swofty_f1_broadcast_overlay_timing_tower", true, -9.4f, -1.4f, -7.0f, 2.8f)));
    m.items.push_back(
        from(fbo, fbo_name, element("swofty_swofty_f1_broadcast_overlay_laps_to_go", true, -1.5f, 3.6f, 1.5f, 5.0f)));
    m.items.push_back(from(fbo, fbo_name, element("swofty_swofty_f1_broadcast_overlay_winner", false, 0, 0, 1, 1)));
    m.items.push_back(
        from("alexs.switchboard", "SWITCHBOARD", element("swofty_alexs_switchboard_switchboard", true, 1.8f, 0.6f, 5.2f, 2.8f)));
    return m;
}

static void grouped_layers()
{
    struct Id {
        std::string id;
    };
    namespace sl = hud::slots;
    std::vector<Id> ids = {{"a.b"}, {"a.b-c"}, {""}, {"swofty.f1-broadcast-overlay"}};
    expect(sl::owner_of(sl::key("swofty.f1-broadcast-overlay", "tower"), ids) == 3,
           "a slot is the addon's whose id its key starts with");
    expect(sl::owner_of(sl::key("a.b-c", "d"), ids) == 1, "the longest id that fits wins");
    expect(sl::owner_of(sl::key("a.b", "tower"), ids) == 0, "a shorter id still finds its own slot");
    expect(o::pretty(sl::slot_of(sl::key("swofty.f1-broadcast-overlay", "laps-to-go"), ids[3].id)) == "Laps To Go",
           "an element's name leaves its addon's id out");
    expect(sl::owner_of(sl::key("gone.addon", "tower"), ids) == -1, "a slot of an addon that isn't on has no owner");

    o::Model m = addon_model();
    auto gs = o::view::groups(m);
    expect(gs.size() == 3 && gs[0].source.id.empty() && gs[1].source.name == "F1 Broadcast Overlay" &&
               gs[2].source.name == "SWITCHBOARD",
           "the game's own elements come first, then each addon by name");
    expect(gs[0].items.size() == 9 && gs[0].on == 6 && gs[1].items.size() == 3 && gs[1].on == 2 && gs[2].on == 1,
           "each element is in the group of who added it");
    expect(!gs[1].items.back()->place.enabled, "what is off the HUD comes last in its group");
    m.items[0].editable = false;
    expect(o::view::groups(m)[0].items.size() == 8, "an element the layout doesn't have is in no group");
    m.items[0].editable = true;

    const std::string tower = "swofty_swofty_f1_broadcast_overlay_timing_tower",
                      laps = "swofty_swofty_f1_broadcast_overlay_laps_to_go";
    const std::string group = "group.swofty.f1-broadcast-overlay", eye = "group.eye.swofty.f1-broadcast-overlay";
    Driver d;
    d.move(960, 600, m);
    expect(d.target("group.game") && d.target(group) && d.target("group.alexs.switchboard") && d.target("list." + tower),
           "the layers list a heading for each source and its elements under it");
    expect(d.target(group)->y0 < d.target("list." + tower)->y0 &&
               d.target("list." + tower)->y1 < d.target("group.alexs.switchboard")->y1,
           "an addon's elements are between its heading and the next");

    d.click("list." + tower, m);
    expect(d.ui.selected == tower && d.env.count(o::Op::hide) == 0, "clicking a row selects its element");
    d.click("eye." + tower, m);
    const o::Cmd *c = d.env.last(o::Op::hide);
    expect(c && c->comp == tower && c->a == 1 && d.ui.selected.empty(), "its eye hides it");
    for (o::Item &it : m.items)
        it.hidden = it.comp == tower;
    size_t before = d.env.count(o::Op::hide);
    d.click(eye, m);
    c = d.env.last(o::Op::hide);
    expect(d.env.count(o::Op::hide) == before + 1 && c->comp == laps && c->a == 1,
           "the heading's eye hides what the addon still shows, and nothing of the others");
    for (o::Item &it : m.items)
        it.hidden = it.comp == tower || it.comp == laps;
    before = d.env.count(o::Op::hide);
    d.click(eye, m);
    expect(d.env.count(o::Op::hide) == before + 2 && d.env.last(o::Op::hide)->a == 0,
           "with all of them hidden it shows them again");
    for (o::Item &it : m.items)
        it.hidden = false;

    d.click(group, m);
    d.move(960, 600, m);
    expect(d.target(group) && !d.target("list." + tower) && d.target("list.dial_f1"), "clicking a heading folds only its group");
    d.click("element." + laps, m);
    d.move(960, 600, m);
    expect(d.ui.selected == laps && d.target("list." + laps), "selecting an element on the HUD unfolds its group");

    for (int i = 0; i < 40; i++)
        m.items.push_back(
            from("many.rows", "Many rows", element(("swofty_many_rows_e" + std::to_string(i)).c_str(), false, 0, 0, 1, 1)));
    d.move(960, 600, m);
    d.click("element.minimap", m);
    d.move(960, 600, m);
    o::Rect panel = *d.target("panel.toolbox");
    expect(d.target("list.minimap") && d.ui.tool_scroll == 0, "a row already in view doesn't scroll the list");
    d.move(panel.cx(), panel.cy(), m);
    d.in.wheel = -20;
    d.frame(m);
    expect(d.ui.tool_scroll > 0 && !d.target("list.minimap"), "the wheel scrolls a long list");
    d.move(960, 600, m);
    d.click("element.dial_f1", m);
    d.move(960, 600, m);
    expect(d.target("list.dial_f1"), "selecting an element scrolls its row into view");
}

static std::string slurp(const char *path)
{
    std::ifstream f(path, std::ios::binary);
    std::stringstream s;
    s << f.rdbuf();
    return s.str();
}

namespace uidb = swofty_core::apply::content::uidb;

static uidb::Node u_text(const std::string &t)
{
    uidb::Node n;
    n.val.type = "stri";
    n.val.value = t;
    return n;
}

static void u_put(uidb::Node &n, const std::string &key, uidb::Node value)
{
    uidb::Val k;
    k.type = "stri";
    k.value = key;
    n.items.emplace_back(std::move(k), std::move(value));
}

static uidb::Node u_layout(const std::string &id, const std::vector<std::array<const char *, 3>> &comps)
{
    uidb::Node list;
    list.kind = uidb::Node::array;
    list.tag = "!ili";
    for (const auto &[name, key, tmpl] : comps) {
        uidb::Node c;
        c.kind = uidb::Node::object;
        u_put(c, "nameId", u_text(name));
        u_put(c, "eDynamicLayout.dynamicKey", u_text(key));
        u_put(c, "eDynamicLayout.dynamicTemplate", u_text(tmpl));
        list.list.push_back(std::move(c));
    }
    uidb::Node l;
    l.kind = uidb::Node::object;
    u_put(l, "id", u_text(id));
    u_put(l, "components", std::move(list));
    return l;
}

static std::string layouts_pkg(bool with_default)
{
    uidb::Node layouts;
    layouts.kind = uidb::Node::array;
    layouts.tag = "!ili";
    layouts.list.push_back(u_layout("race", {{{"race_objective", "dynamic_race_objectives", "hud_dynamic_race_objectives"}},
                                             {{"swofty_fbo_winner", "swofty_fbo_winner", "swofty_fbo_winner"}}}));
    layouts.list.push_back(u_layout("qualifying", {{{"timing_pill_stack_qualifying", "timing_pill_stack", "hud_q"}}}));
    layouts.list.push_back(u_layout("practice", {{{"speed_trap", "speed_trap", "hud_speed_trap"}}}));
    layouts.list.push_back(u_layout("time_trial", {}));
    layouts.list.push_back(u_layout("elimination", {{{"timing_pill_stack_default", "timing_pill_stack", "excluded"}},
                                                    {{"swofty_fbo_winner", "swofty_fbo_winner", "swofty_fbo_winner"}}}));
    if (with_default)
        layouts.list.push_back(u_layout("default", {{{"map", "minimap", "hud_dynamic_minimap"}},
                                                    {{"timing_pill_stack_default", "timing_pill_stack", "hud_t"}},
                                                    {{"swofty_fbo_tower", "swofty_fbo_tower", "swofty_fbo_tower"}}}));
    uidb::Pkg pkg;
    uidb::Data strings;
    strings.type = "stri";
    pkg.tables.push_back(std::move(strings));
    pkg.root.kind = uidb::Node::object;
    u_put(pkg.root, "layouts", std::move(layouts));
    return pkg.write();
}

static void session_layouts()
{
    std::string why;
    o::SessionComponents sc = o::session_components(layouts_pkg(true), why);
    expect(sc.known, "the session layouts read from hud_layouts.uidl");
    int race = o::profile_of("race"), quali = o::profile_of("qualifying"), prac = o::profile_of("practice"),
        tt = o::profile_of("time_trial"), elim = o::profile_of("elimination");
    expect(sc.has(race, "minimap") && sc.has(tt, "minimap") && sc.has(elim, "minimap"),
           "a default component is in every session, by its dynamic key");
    expect(sc.has(race, "swofty_fbo_tower") && sc.has(prac, "swofty_fbo_tower"), "a slot of every session is in each tab");
    expect(sc.has(race, "swofty_fbo_winner") && sc.has(elim, "swofty_fbo_winner"), "a race slot is in race and elimination");
    expect(!sc.has(quali, "swofty_fbo_winner") && !sc.has(prac, "swofty_fbo_winner") && !sc.has(tt, "swofty_fbo_winner"),
           "and in no other tab");
    expect(sc.has(prac, "speed_trap") && !sc.has(race, "speed_trap"), "a session's own component is only in that session");
    expect(sc.has(quali, "timing_pill_stack") && sc.has(race, "timing_pill_stack"),
           "a session that swaps a default component's template keeps it");
    expect(!sc.has(elim, "timing_pill_stack"), "an excluded template takes a default component out of that session");
    expect(!sc.has(race, "map"), "a component is named by its dynamic key, not its nameId");

    o::SessionComponents none = o::session_components("not a package", why);
    expect(!none.known && none.has(quali, "swofty_fbo_winner") && !why.empty(),
           "bytes that do not read leave every element in every tab");
    o::SessionComponents no_default = o::session_components(layouts_pkg(false), why);
    expect(!no_default.known && why.find("default") != std::string::npos, "a package without the default layout is not trusted");
}

struct LiveHeap {
    std::vector<uint8_t> bytes = std::vector<uint8_t>(0x2000);
    static constexpr uintptr_t BASE = 0x10000;
    bool readable(uintptr_t a, size_t n) const { return a >= BASE && a + n <= BASE + bytes.size(); }
    uintptr_t translate(uintptr_t a) const { return reinterpret_cast<uintptr_t>(bytes.data()) + (a - BASE); }
    template <class T> void put(uintptr_t a, T v) { std::memcpy(bytes.data() + (a - BASE), &v, sizeof v); }
    void text(uintptr_t a, const char *t) { std::memcpy(bytes.data() + (a - BASE) + o::STR_CHARS, t, std::strlen(t) + 1); }
};

static void live_layout()
{
    constexpr uintptr_t PATH = 0x10100, ROOT = 0x10200, RACE = 0x10280, DEF = 0x10300;
    LiveHeap h;
    hud::slots::Reader<LiveHeap> r{h};
    h.text(ROOT, "hud_layouts");
    h.text(RACE, "race");
    h.text(DEF, "default");
    h.put(PATH + o::PATH_ROOT, ROOT);
    h.put(PATH + o::PATH_PARTS, RACE);
    h.put(PATH + o::PATH_PARTS + 8, DEF);
    h.put<uint64_t>(PATH + o::PATH_COUNT, 2);
    o::LivePath p;
    expect(o::read_path(r, PATH, p) && p.text() == "hud_layouts/race/default" && p.layout() == "race",
           "live: the HUD screen's path reads as root and parts");
    expect(p == o::live_path("hud_layouts", "race"), "live: a tab's path is the session path's shape");
    h.put<uint64_t>(PATH + o::PATH_COUNT, 1);
    h.put(PATH + o::PATH_PARTS, DEF);
    expect(o::read_path(r, PATH, p) && p.layout().empty() && p == o::live_path("hud_layouts", ""),
           "live: a session without its own layout builds default alone");
    h.put<uint64_t>(PATH + o::PATH_COUNT, 5);
    expect(!o::read_path(r, PATH, p), "live: a path of more parts than the game's is refused");
    h.put<uint64_t>(PATH + o::PATH_COUNT, 2);
    h.put(PATH + o::PATH_PARTS + 8, uintptr_t(0x90000));
    expect(!o::read_path(r, PATH, p), "live: a part that does not read is refused");

    expect(o::is_live_hud(0x5440, 0x5740, false), "live: the HUD screen's own build is recognised");
    expect(!o::is_live_hud(0x52b0, 0, true), "live: the editor's layout switch is not the HUD screen");
    expect(!o::is_live_hud(0x5440, 0x5740, true) && !o::is_live_hud(0x5440, 0x5700, false),
           "live: another caller is not the HUD screen");

    o::LiveHud hud;
    o::LivePath want;
    expect(!o::steer(hud, true, "qualifying", want), "live: nothing is rebuilt before the game built the HUD screen");
    hud.dynamic = 0x5440;
    hud.session = hud.shown = o::live_path("hud_layouts", "race");
    expect(!o::steer(hud, true, "race", want), "live: the session's own tab leaves the HUD as built");
    expect(o::steer(hud, true, "qualifying", want) && want.text() == "hud_layouts/qualifying/default",
           "live: another tab rebuilds the HUD for that layout");
    hud.shown = want;
    expect(!o::steer(hud, true, "qualifying", want), "live: a tab already shown is not rebuilt again");
    expect(o::steer(hud, false, "", want) && want == hud.session, "live: closing the editor builds the session's layout again");
    expect(o::steer(hud, true, "", want) && want == hud.session, "live: an unread editor layout keeps the session's");
    hud.shown = hud.session;
    expect(!o::steer(hud, false, "", want), "live: a closed editor over the session's layout does nothing");
}

static void live_starts()
{
    constexpr uintptr_t DYN = 0x10400, KIDS = 0x10600, VM = 0x11000, VM_SIZE = 0x280;
    LiveHeap h;
    hud::slots::Reader<LiveHeap> r{h};
    std::vector<o::Child> kids;
    expect(o::read_children(r, DYN, kids) && kids.empty(), "starts: an empty layout reads as no elements");
    const uint8_t flags[] = {o::VM_BOUND | o::VM_ACTIVE, o::VM_BOUND, 0, o::VM_BOUND};
    for (size_t i = 0; i < 4; i++) {
        uintptr_t vm = VM + i * VM_SIZE;
        h.put(KIDS + i * 8, vm);
        h.put<uint32_t>(vm + o::VM_ID, uint32_t(100 + i));
        h.put<uint8_t>(vm + o::VM_FLAGS, flags[i]);
    }
    h.put(DYN + o::DYN_CHILDREN, KIDS);
    h.put(DYN + o::DYN_CHILDREN_END, KIDS + 4 * 8);
    expect(o::read_children(r, DYN, kids) && kids.size() == 4 && kids[1].id == 101 && kids[1].flags == o::VM_BOUND,
           "starts: the layout's elements read with their binding id and flags");

    o::Starts s = o::plan_starts(kids, o::VM_ACTIVE, true);
    expect(s.ids == std::vector<uint32_t>{101, 103}, "starts: only bound, idle elements are started");
    expect(s.children == 4 && s.running == 1 && s.idle == 2 && s.unbound == 1 && !s.settled(),
           "starts: running, idle and unbound elements are counted");
    expect(o::plan_starts(kids, 0, true).ids.empty(), "starts: nothing starts while the HUD screen is not active");
    expect(o::plan_starts(kids, o::VM_ACTIVE, false).ids.empty(), "starts: nothing starts while the binding manager is off");
    std::vector<o::Child> running = {{1, 1, o::VM_ACTIVE | o::VM_BOUND}, {2, 2, o::VM_ACTIVE}};
    expect(o::plan_starts(running, o::VM_ACTIVE, true).ids.empty() && o::plan_starts(running, o::VM_ACTIVE, true).settled(),
           "starts: a layout whose elements all run is settled and starts nothing again");
    std::vector<o::Child> no_id = {{1, 0, o::VM_BOUND}};
    expect(o::plan_starts(no_id, o::VM_ACTIVE, true).ids.empty(), "starts: an element without a binding id is not started");

    h.put(DYN + o::DYN_CHILDREN_END, KIDS + 4 * 8 + 4);
    expect(!o::read_children(r, DYN, kids), "starts: a torn element list is refused");
    h.put(DYN + o::DYN_CHILDREN_END, KIDS + (o::MAX_CHILDREN + 1) * 8);
    expect(!o::read_children(r, DYN, kids), "starts: an element list longer than any layout is refused");
    h.put(DYN + o::DYN_CHILDREN_END, KIDS + 5 * 8);
    expect(o::read_children(r, DYN, kids) && kids.size() == 4, "starts: an empty element slot is skipped");
    h.put(KIDS + 4 * 8, uintptr_t(0x90000));
    expect(!o::read_children(r, DYN, kids), "starts: an element that does not read is refused");

    o::BindingMsg m;
    m.id = m.id2 = 7;
    expect(m.type == 0x4d && m.kind == 0 && m.spare == 0, "starts: the start message is binding message 0x4d kind 0");
}

static void history()
{
    int race = o::profile_of("race"), prac = o::profile_of("practice");
    o::Library lib;
    lib.presets = {{"p1", "Low dials", {{"dial_f1", patch(o::POS, 0, -1)}}}, {"p2", "Minimal", {}}};
    lib.profiles[size_t(race)].layers = {{"p1", true}, {"p2", true}};
    lib.profiles[size_t(prac)].layers = {{"p1", true}};
    lib.next_id = 3;
    o::History h;
    auto edit = [&](int p, const char *comp, float x) {
        o::Snapshot before = o::snapshot_of(lib, p);
        lib.profiles[size_t(p)].edits[comp] = patch(o::POS, x, 0);
        h.change(p, std::move(before), o::snapshot_of(lib, p));
    };
    auto x_of = [&](int p, const char *comp) {
        auto it = lib.profiles[size_t(p)].edits.find(comp);
        return it == lib.profiles[size_t(p)].edits.end() ? -99.0f : it->second.p.x;
    };

    edit(race, "minimap", 1);
    edit(prac, "minimap", 5);
    edit(race, "minimap", 2);
    expect(h.undo_count(race) == 2 && h.undo_count(prac) == 1, "each tab keeps its own steps");
    expect(h.undo(lib, race) && near(x_of(race, "minimap"), 1) && near(x_of(prac, "minimap"), 5),
           "undo on Race changes Race only");
    expect(h.redo_count(race) == 1 && h.redo(lib, race) && near(x_of(race, "minimap"), 2), "redo puts it back");
    h.undo(lib, race);
    edit(race, "lap_counter", 3);
    expect(h.redo_count(race) == 0, "a new edit drops the steps to redo");
    expect(h.undo(lib, prac) && x_of(prac, "minimap") < -98 && !h.undo(lib, prac), "Practice undoes its own edit and no more");

    size_t steps = h.undo_count(race);
    h.begin(lib, race);
    for (float x : {4.0f, 4.5f, 5.0f, 6.0f})
        lib.profiles[size_t(race)].edits["minimap"] = patch(o::POS, x, 0);
    h.end_all(lib);
    expect(h.undo_count(race) == steps + 1, "a drag is one step");
    h.undo(lib, race);
    expect(near(x_of(race, "minimap"), 1), "undoing the drag puts the element where the drag started");
    h.redo(lib, race);
    h.begin(lib, race);
    h.end_all(lib);
    expect(h.undo_count(race) == steps + 1, "a press that moves nothing adds no step");
    h.begin(lib, race);
    lib.profiles[size_t(race)].edits["minimap"] = patch(o::POS, 7, 0);
    expect(h.undo(lib, race) && near(x_of(race, "minimap"), 6), "undo mid-drag ends the drag and undoes it");

    {
        o::Snapshot before = o::snapshot_of(lib, race);
        o::remove_layer(lib, race, 1);
        h.change(race, std::move(before), o::snapshot_of(lib, race));
    }
    expect(!o::find(lib, "p2"), "removing the only use of a preset deletes it");
    h.undo(lib, race);
    expect(o::find(lib, "p2") && lib.profiles[size_t(race)].layers.size() == 2 &&
               lib.profiles[size_t(race)].layers[1].preset == "p2",
           "undo brings the layer and its preset back");
    {
        o::Snapshot before = o::snapshot_of(lib, race);
        o::find(lib, "p1")->name = "Wet";
        h.change(race, std::move(before), o::snapshot_of(lib, race));
    }
    h.undo(lib, race);
    expect(o::find(lib, "p1")->name == "Low dials", "undo takes a rename back");
    {
        o::Snapshot before = o::snapshot_of(lib, race);
        lib.profiles[size_t(race)].layers[0].on = false;
        o::move_layer(lib, race, 0, 1);
        h.change(race, std::move(before), o::snapshot_of(lib, race));
    }
    h.undo(lib, race);
    expect(lib.profiles[size_t(race)].layers[0].preset == "p1" && lib.profiles[size_t(race)].layers[0].on,
           "undo takes a toggle and a reorder back");
    {
        o::Snapshot before = o::snapshot_of(lib, race);
        std::string id = o::save_edits(lib, race, "Race preset");
        h.change(race, std::move(before), o::snapshot_of(lib, race));
        expect(o::find(lib, id) != nullptr, "saving edits makes a preset");
        h.undo(lib, race);
        expect(!o::find(lib, id) && !lib.profiles[size_t(race)].edits.empty(),
               "undoing a save puts the edits back and drops the preset no stack uses");
        h.redo(lib, race);
        expect(o::find(lib, id) && lib.profiles[size_t(race)].edits.empty(), "redo saves it again");
    }

    o::History cap;
    o::Library one;
    for (int i = 0; i < int(o::HISTORY_MAX) + 20; i++) {
        o::Snapshot before = o::snapshot_of(one, race);
        one.profiles[size_t(race)].edits["minimap"] = patch(o::POS, float(i), 0);
        cap.change(race, std::move(before), o::snapshot_of(one, race));
    }
    expect(cap.undo_count(race) == o::HISTORY_MAX, "a tab keeps the last 100 steps");
    cap.clear();
    expect(cap.undo_count(race) == 0 && cap.redo_count(race) == 0, "clearing drops every step");
}

static void preview(const char *out_dir)
{
    hud::drawlist::Registry reg;
    std::mutex lock;
    std::shared_ptr<hud::ttf::TtfFace> display, bold;
    std::string why;
    if (const char *p = std::getenv("OSD_FONT_DISPLAY"))
        display = hud::ttf::TtfFace::open(slurp(p), reg, lock, "display:", 250, why);
    if (const char *p = std::getenv("OSD_FONT_BOLD"))
        bold = hud::ttf::TtfFace::open(slurp(p), reg, lock, "bold:", 250, why);
    o::Model m = addon_model();
    m.undo = 3;
    for (o::Item &it : m.items)
        it.hidden = it.comp == "timing_tower";
    Driver d;
    d.display = display.get();
    d.bold = bold.get();
    d.move(960, 600, m);
    d.click("element.swofty_alexs_switchboard_switchboard", m);
    if (const o::Rect *box = d.target("element.swofty_swofty_f1_broadcast_overlay_laps_to_go"))
        d.move(box->cx(), box->cy(), m);
    const int W = 1920, H = 1080;
    std::vector<float> px(size_t(W) * H * 3);
    hud::img::Pixels bg;
    std::string bg_why;
    const char *bg_path = std::getenv("OSD_BACKGROUND");
    if (bg_path && hud::img::decode(slurp(bg_path), bg, bg_why) && bg.width == uint32_t(W) && bg.height == uint32_t(H)) {
        for (size_t i = 0; i < size_t(W) * H; i++)
            for (int k = 0; k < 3; k++)
                px[i * 3 + size_t(k)] = float(bg.rgba[i * 4 + size_t(k)]) / 255.0f;
    } else {
        for (int y = 0; y < H; y++)
            for (int x = 0; x < W; x++) {
                float t = float(y) / H;
                float *p = &px[(size_t(y) * W + size_t(x)) * 3];
                p[0] = 0.18f + 0.1f * t;
                p[1] = 0.22f + 0.08f * t;
                p[2] = 0.28f + 0.02f * t;
            }
    }
    hud::img::Pixels builtin;
    hud::img::grey(hud::font::ATLAS_PNG, hud::font::ATLAS_PNG_SIZE, builtin);
    std::vector<hud::img::Pixels> pages(reg.image_count());
    std::map<int, const hud::img::Pixels *> tex{{hud::drawlist::TEX_FONT, &builtin}};
    for (size_t i = 0; i < pages.size(); i++)
        if (const hud::drawlist::Image *im = reg.image(int(i)); im && im->channels == 1) {
            pages[i].width = im->width;
            pages[i].height = im->height;
            pages[i].rgba = im->rgba;
            tex[int(i) + 1] = &pages[i];
        }
    test_raster::raster(d.f, tex, px, W, H);
    std::string path = std::string(out_dir) + "/osd-editor-preview.png";
    if (test_raster::write_png(px, W, H, path))
        std::printf("wrote %s\n", path.c_str());
}

static void editor_gate_test()
{
    expect(!std::strcmp(o::PLAYER_OPTION, "hud_editor"), "core toggle id is hud_editor");
    expect(o::editor_gate(false, o::Toggle::unset).on, "editor defaults on when settings.json lacks hud_editor");
    expect(o::editor_gate(false, o::Toggle::on).on, "editor stays on when hud_editor is on");
    o::Gate off = o::editor_gate(false, o::Toggle::off);
    expect(!off.on && std::strstr(off.why, "settings") != nullptr, "hud_editor=false disables the HUD editor");
    o::Gate env = o::editor_gate(true, o::Toggle::on);
    expect(!env.on && std::strstr(env.why, "SWOFTY_OSD_EDITOR=0") != nullptr,
           "SWOFTY_OSD_EDITOR=0 disables the HUD editor even when hud_editor is on");
    expect(!o::editor_gate(true, o::Toggle::off).on, "both off still disables the HUD editor");
}

static void close_log()
{
    const int race = o::profile_of("race"), tt = o::profile_of("time_trial");
    std::array<o::Places, o::PROFILES> opened{};
    for (int p : {race, tt})
        opened[size_t(p)] = defaults();
    std::array<o::Places, o::PROFILES> live = opened;
    const std::map<std::string, hud::slots::Default> none;
    expect(o::close_summary(opened, live, live, none).empty(), "nothing changed and nothing taken writes no line");
    live[size_t(race)]["minimap"].enabled = false;
    live[size_t(race)]["dial_f1"] = {2, -4, 1, 1.5f, true};
    live[size_t(race)]["speed_trap"].opacity = 0.5f;
    expect(o::close_summary(opened, live, live, none) == "RACE: dial_f1 (moved, resized), minimap (off)",
           "the close line names each element and what changed");
    live[size_t(tt)]["speed_trap"].enabled = true;
    expect(o::close_summary(opened, live, live, none) ==
               "RACE: dial_f1 (moved, resized), minimap (off); TIME TRIAL: speed_trap (on)",
           "changes on two tabs are named under each");
    expect(o::close_summary(opened, live, live, none, 2) == "RACE: dial_f1 (moved, resized), minimap (off); 1 more",
           "the close line stops naming after its limit");
}

static void close_log_taken()
{
    const int race = o::profile_of("race"), tt = o::profile_of("time_trial");
    std::array<o::Places, o::PROFILES> opened{};
    std::map<std::string, hud::slots::Default> reads;
    for (int i = 0; i < 8; i++) {
        const std::string comp = "swofty_acme_" + std::to_string(i);
        for (int p : {race, tt})
            opened[size_t(p)][comp] = {0, 1, 1, 1, true};
        reads[comp] = {true, 0, 1};
    }
    for (int p : {race, tt})
        opened[size_t(p)]["minimap"] = {-8, -4, 1, 1, true};
    std::array<o::Places, o::PROFILES> live = opened;
    for (auto &[comp, place] : live[size_t(race)])
        if (comp != "minimap")
            place.x = 3;
    opened = live;
    live[size_t(tt)]["minimap"].enabled = false;
    const std::string taken = o::close_summary(opened, live, live, reads);
    expect(taken.rfind("TIME TRIAL: minimap (off). Placements taken from another tab: TIME TRIAL: swofty_acme_0 (RACE's, on), ",
                       0) == 0,
           "a change is named before the placements other tabs are taken from, which cannot push it out");
    expect(taken.find("swofty_acme_5") != std::string::npos && taken.find("swofty_acme_6") == std::string::npos &&
               taken.find("; 2 more") != std::string::npos,
           "the taken placements have a limit of their own");

    std::map<std::string, hud::slots::Default> one{{"swofty_acme_0", {true, 0, 1}}};
    live[size_t(race)]["swofty_acme_0"].enabled = false;
    opened = live;
    expect(o::close_summary(opened, live, live, one) ==
               "Placements taken from another tab: TIME TRIAL: swofty_acme_0 (RACE's, off)",
           "a taken placement says whether it is on");
    one["swofty_acme_0"] = {};
    expect(o::close_summary(opened, live, live, one).empty(),
           "a slot read without a default keeps its own tab's entry, as in a session");
    expect(o::close_summary(opened, live, live, {}).empty(), "a slot nothing has read is left out");
}

static void discarding()
{
    const int race = o::profile_of("race");
    o::Library at_open;
    at_open.profiles[size_t(race)].edits["minimap"] = patch(o::POS, 1, 1);
    o::Library lib = at_open;
    lib.profiles[size_t(race)].edits["minimap"] = patch(o::SHOWN, 0, 0, false);
    lib.profiles[size_t(race)].edits["dial_f1"] = patch(o::POS, 2, 2);
    o::set_hidden(lib, race, "speed_trap", true);
    o::discard(lib, at_open);
    expect(o::same(lib.profiles[size_t(race)].edits, at_open.profiles[size_t(race)].edits),
           "closing without saving puts the edits back");
    expect(o::is_hidden(lib, race, "speed_trap"), "and keeps what the eye hid");
}

int main(int argc, char **argv)
{
    editor_gate_test();
    keys();
    composition();
    saved_base();
    copying();
    files();
    canvas();
    fonts();
    ui_interaction();
    session_layouts();
    history();
    scripted_undo();
    close_log();
    close_log_taken();
    discarding();
    hidden_logic();
    linked_panels();
    scripted_hide();
    grouped_layers();
    live_layout();
    live_starts();
    if (argc > 1)
        preview(argv[1]);
    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
