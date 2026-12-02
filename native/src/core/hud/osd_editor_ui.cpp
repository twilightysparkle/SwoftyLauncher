#include "core/hud/osd_editor.hpp"

#include "core/hud/hud_ttf.hpp"
#include "core/hud/osd_editor_view.hpp"
#include "core/hud/overlay/overlay.hpp"
#include "core/hud/overlay/textures.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <atomic>
#include <deque>
#include <memory>
#include <mutex>

extern "C" const SwoftyGameAssets *SwoftyCoreGameAssets(void);

namespace hud::osd {

namespace {

namespace dl = hud::drawlist;
using hud::input::Ev;
using hud::overlay::overlay;
using view::K_SHIFT;

constexpr uint64_t HOLD_MS = 300;
const char *FOCUS_OWNER = "core.osd-editor";
const char *URI_DISPLAY = "eaid://ui_package/art/fonts/formula1_cyrgrk-display-reg-web.font";
const char *URI_BOLD = "eaid://ui_package/art/fonts/formula1-tv-600_bold_web.font";

struct Fonts {
    std::shared_ptr<hud::ttf::TtfFace> display, bold;
    std::atomic<int> state{0};
};

Fonts &fonts()
{
    static Fonts *f = new Fonts;
    return *f;
}

std::shared_ptr<hud::ttf::TtfFace> game_font(const char *uri, const char *id)
{
    const SwoftyGameAssets *ga = SwoftyCoreGameAssets();
    size_t len = 0;
    if (!ga || !ga->available() || ga->read(uri, SWOFTY_GAME_ALL_FRAGMENTS, nullptr, 0, &len) != SWOFTY_TOO_SMALL || !len)
        return nullptr;
    std::string bytes(len, '\0');
    if (ga->read(uri, SWOFTY_GAME_ALL_FRAGMENTS, bytes.data(), bytes.size(), &len) != SWOFTY_ASSET_OK)
        return nullptr;
    std::string ttf = embedded_ttf(bytes);
    if (ttf.empty())
        return nullptr;
    std::string why;
    auto face =
        hud::ttf::TtfFace::open(std::move(ttf), overlay.reg, overlay.reg_lock,
                                std::string("\x01") + FOCUS_OWNER + "\n" + id + "\n", int(hud::overlay::TEX_MAX) - 2, why);
    if (face)
        face->warm(0x20, 0x7e);
    return face;
}

DWORD WINAPI load_fonts(void *)
{
    Fonts &f = fonts();
    f.display = game_font(URI_DISPLAY, "display");
    f.bold = game_font(URI_BOLD, "bold");
    swofty::log("[osd-editor] the game's fonts for the editor: Formula1 Display %s, Formula1 TV Bold %s",
                f.display ? "loaded" : "unavailable (the built-in font draws)",
                f.bold ? "loaded" : "unavailable (the built-in font draws)");
    f.state.store(2, std::memory_order_release);
    return 0;
}

void want_fonts()
{
    int expect = 0;
    if (!fonts().state.compare_exchange_strong(expect, 1))
        return;
    HANDLE t = CreateThread(nullptr, 0, load_fonts, nullptr, 0, nullptr);
    if (t)
        CloseHandle(t);
    else
        fonts().state.store(2);
}

struct Step {
    hud::input::Event e;
};

struct Glue final : view::Env {
    view::Ui ui;
    std::mutex pub_lock;
    std::vector<view::Hit> pub_hits;
    std::string pub_selected, pub_drag;
    std::mutex script_lock;
    std::deque<Step> script;
    bool focused = false;

    void push(const Cmd &c) override { hud::osd::push(c); }
    void focus(bool on) override
    {
        if (!on && !focused)
            return;
        focused = on;
        std::string before;
        overlay.input.take_focus(FOCUS_OWNER, on, before);
    }
};

Glue &glue()
{
    static Glue *g = new Glue;
    return *g;
}

void script_tick(Glue &g)
{
    std::lock_guard<std::mutex> l(g.script_lock);
    if (g.script.empty())
        return;
    overlay.input.inject(g.script.front().e);
    g.script.pop_front();
}

void publish(Glue &g)
{
    const view::Ui &s = g.ui;
    std::lock_guard<std::mutex> l(g.pub_lock);
    g.pub_hits = s.hits;
    g.pub_selected = s.selected;
    using view::Drag;
    g.pub_drag = s.drag == Drag::none      ? ""
                 : s.drag == Drag::move    ? "move"
                 : s.drag == Drag::scale   ? "scale"
                 : s.drag == Drag::toolbox ? "toolbox"
                                           : "slider";
}

}

void paint(dl::Frame &f, uint64_t now)
{
    Glue &g = glue();
    if (!drawing()) {
        g.focus(false);
        return;
    }
    view::Ui &s = g.ui;
    bool lib_changed = false;
    Model m = snapshot(s.lib_serial, lib_changed);
    if (!m.open) {
        g.focus(false);
        return;
    }
    if (lib_changed)
        s.lib_serial = m.lib_serial;
    else
        m.lib = std::move(s.m.lib);
    s.m = std::move(m);
    want_fonts();
    overlay.input.hold_mouse(now + HOLD_MS);
    script_tick(g);
    dl::Face *display = nullptr, *bold = nullptr;
    if (fonts().state.load(std::memory_order_acquire) == 2) {
        display = fonts().display.get();
        bold = fonts().bold.get();
    }
    dl::reset_state(f);
    bool was_renaming = s.renaming;
    view::frame(s, g, f, overlay.input.frame_snapshot(), now, display, bold);
    if (was_renaming && !s.renaming)
        g.focus(false);
    publish(g);
}

std::string ui_state_json()
{
    Glue &s = glue();
    std::lock_guard<std::mutex> g(s.pub_lock);
    std::string o = "{\"selected\":" + json_str(s.pub_selected) + ",\"drag\":" + json_str(s.pub_drag) +
                    ",\"fonts\":" + std::to_string(fonts().state.load()) + ",\"targets\":{";
    bool first = true;
    for (const view::Hit &h : s.pub_hits) {
        o += std::string(first ? "" : ",") + json_str(h.name) + ":[" + json_num(h.r.x0) + "," + json_num(h.r.y0) + "," +
             json_num(h.r.x1) + "," + json_num(h.r.y1) + "]";
        first = false;
    }
    return o + "}}";
}

bool ui_target(const std::string &name, float &x, float &y)
{
    Glue &s = glue();
    std::lock_guard<std::mutex> g(s.pub_lock);
    for (const view::Hit &h : s.pub_hits)
        if (h.name == name) {
            x = h.r.cx();
            y = h.r.cy();
            return true;
        }
    return false;
}

namespace {

bool point_of(const json::Value &v, float &x, float &y, std::string &why)
{
    if (v.type == json::Value::Arr && v.a.size() == 2 && v.a[0].type == json::Value::Num && v.a[1].type == json::Value::Num) {
        x = float(v.a[0].n);
        y = float(v.a[1].n);
        return true;
    }
    if (v.type == json::Value::Str) {
        std::string name = v.s;
        float ox = 0, oy = 0;
        size_t plus = name.find('+');
        if (plus != std::string::npos) {
            std::sscanf(name.c_str() + plus + 1, "%f,%f", &ox, &oy);
            name.resize(plus);
        }
        if (ui_target(name, x, y)) {
            x += ox;
            y += oy;
            return true;
        }
        why = "the editor draws no " + name;
        return false;
    }
    why = "a point is [x, y] in framebuffer pixels or the name of something the editor draws (read osd.ui)";
    return false;
}

void queue(std::vector<Step> steps)
{
    Glue &s = glue();
    std::lock_guard<std::mutex> g(s.script_lock);
    for (Step &st : steps)
        s.script.push_back(st);
}

}

bool test_set(const std::string &path, const json::Value &v, std::string &out, std::string &why)
{
    if (!drawing() && path != "osd.profile") {
        why = "the HUD editor is not open";
        return false;
    }
    std::vector<Step> steps;
    if (path == "osd.mouse") {
        std::string kind = v["kind"].str();
        float x = float(v["x"].type == json::Value::Num ? v["x"].n : -1),
              y = float(v["y"].type == json::Value::Num ? v["y"].n : -1);
        if (v["at"].type != json::Value::Null && !point_of(v["at"], x, y, why))
            return false;
        Ev ev = kind == "down" ? Ev::down : kind == "up" ? Ev::up : kind == "wheel" ? Ev::wheel : Ev::move;
        if (kind == "wheel") {
            steps.push_back({{Ev::move, 0, x, y}});
            steps.push_back({{Ev::wheel, 0, float(v["delta"].type == json::Value::Num ? v["delta"].n : 1), 0}});
        } else {
            steps.push_back({{ev, ev == Ev::move ? 0u : uint32_t(SWOFTY_MOUSE_LEFT), x, y}});
        }
    } else if (path == "osd.click") {
        float x = 0, y = 0;
        if (!point_of(v.type == json::Value::Obj ? v["at"] : v, x, y, why))
            return false;
        steps.push_back({{Ev::move, 0, x, y}});
        steps.push_back({{Ev::down, SWOFTY_MOUSE_LEFT, x, y}});
        steps.push_back({{Ev::up, SWOFTY_MOUSE_LEFT, x, y}});
        out = "{\"x\":" + json_num(x) + ",\"y\":" + json_num(y) + "}";
    } else if (path == "osd.drag") {
        float x0 = 0, y0 = 0, x1 = 0, y1 = 0;
        if (!point_of(v["from"], x0, y0, why) || !point_of(v["to"], x1, y1, why))
            return false;
        int n = int(std::clamp<long long>(v["steps"].num(12), 1, 120));
        steps.push_back({{Ev::move, 0, x0, y0}});
        steps.push_back({{Ev::down, SWOFTY_MOUSE_LEFT, x0, y0}});
        for (int i = 1; i <= n; i++) {
            float k = float(i) / float(n);
            steps.push_back({{Ev::move, 0, x0 + (x1 - x0) * k, y0 + (y1 - y0) * k}});
        }
        steps.push_back({{Ev::move, 0, x1, y1}});
        steps.push_back({{Ev::up, SWOFTY_MOUSE_LEFT, x1, y1}});
        out = "{\"from\":[" + json_num(x0) + "," + json_num(y0) + "],\"to\":[" + json_num(x1) + "," + json_num(y1) + "]}";
    } else if (path == "osd.wheel") {
        float x = 0, y = 0;
        if (!point_of(v["at"], x, y, why))
            return false;
        steps.push_back({{Ev::move, 0, x, y}});
        if (v["shift"].type == json::Value::Bool && v["shift"].b)
            steps.push_back({{Ev::key_down, K_SHIFT, 0, 0}});
        steps.push_back({{Ev::wheel, 0, float(v["delta"].type == json::Value::Num ? v["delta"].n : 1), 0}});
        if (v["shift"].type == json::Value::Bool && v["shift"].b)
            steps.push_back({{Ev::key_up, K_SHIFT, 0, 0}});
    } else if (path == "osd.key") {
        uint32_t vk = uint32_t(v.type == json::Value::Num ? v.n : v["vk"].num(0));
        if (!vk || vk > 255) {
            why = "osd.key takes a virtual key code (46 is Delete), or {\"vk\", \"ctrl\", \"shift\"}";
            return false;
        }
        std::vector<uint32_t> mods;
        if (v["ctrl"].type == json::Value::Bool && v["ctrl"].b)
            mods.push_back(view::K_CONTROL);
        if (v["shift"].type == json::Value::Bool && v["shift"].b)
            mods.push_back(view::K_SHIFT);
        for (uint32_t m : mods)
            steps.push_back({{Ev::key_down, m, 0, 0}});
        steps.push_back({{Ev::key_down, vk, 0, 0}});
        steps.push_back({{Ev::key_up, vk, 0, 0}});
        for (uint32_t m : mods)
            steps.push_back({{Ev::key_up, m, 0, 0}});
    } else if (path == "osd.text") {
        for (char c : v.str())
            steps.push_back({{Ev::chr, uint32_t(uint8_t(c)), 0, 0}});
    } else if (path == "osd.profile") {
        int p = profile_of(v.str());
        if (p < 0) {
            why = "osd.profile takes practice, qualifying, race, time_trial or elimination";
            return false;
        }
        Cmd c;
        c.op = Op::profile;
        c.a = p;
        push(c);
        return true;
    } else {
        why = "no setter for " + path + " (osd.mouse, osd.click, osd.drag, osd.wheel, osd.key, osd.text, osd.profile)";
        return false;
    }
    size_t n = steps.size();
    queue(std::move(steps));
    if (out.empty())
        out = "{\"steps\":" + std::to_string(n) + "}";
    swofty::log("[osd-editor] test %s: %zu input step(s) %s", path.c_str(), n, out.c_str());
    return true;
}

}
