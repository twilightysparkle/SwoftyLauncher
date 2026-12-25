#pragma once

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <set>
#include <string>
#include <vector>

#include "core/hud/hud_drawlist.hpp"
#include "core/hud/hud_input.hpp"
#include "core/hud/osd_editor.hpp"

// The HUD editor's overlay: session tabs, toolbox, layers panel, inspector and the canvas tools, drawn into a draw
// list from the flow thread's Model and the frame's input snapshot. Commands go out through Env. No Windows or game
// calls, so native/test/osd_editor_test.cpp drives and draws it on the host.
namespace hud::osd::view {

namespace dl = hud::drawlist;

inline constexpr uint32_t PANEL = 0x131318f4u;
inline constexpr uint32_t PANEL_HEAD = 0x1d1d24ffu;
inline constexpr uint32_t BORDER = 0xffffff1au;
inline constexpr uint32_t HOT_BORDER = 0xffffffd8u;
inline constexpr uint32_t ROW_HOVER = 0xffffff14u;
inline constexpr uint32_t ROW_ACTIVE = 0xffffff22u;
inline constexpr uint32_t LINE = 0xffffff1fu;
inline constexpr uint32_t TEXT = 0xffffffffu;
inline constexpr uint32_t MUTED = 0xa9abb8ffu;
inline constexpr uint32_t FAINT = 0x6d7080ffu;
inline constexpr uint32_t RED = 0xe10600ffu;
inline constexpr uint32_t RED_HI = 0xff2a1affu;
inline constexpr uint32_t GUIDE = 0xff5a4cd0u;
inline constexpr uint32_t OUTLINE = 0xffffff4cu;
inline constexpr uint32_t OUTLINE_HOVER = 0xffffffb0u;
inline constexpr uint32_t SHADOW = 0x00000080u;

inline constexpr uint64_t SETTLE_MS = 300, NOTE_MS = 3500, REVEAL_MS = 1000;
inline constexpr float STEP_SCALE = 0.05f, STEP_OPACITY = 0.05f;
inline constexpr uint32_t K_DELETE = 0x2e, K_ENTER = 0x0d, K_ESCAPE = 0x1b, K_BACKSPACE = 0x08, K_SHIFT = 0x10, K_ALT = 0x12;
inline constexpr uint32_t K_CONTROL = 0x11, K_Y = 0x59, K_Z = 0x5a;

struct Hit {
    std::string name;
    Rect r;
};

enum class Drag { none, move, scale, toolbox, opacity, scale_slider };

struct Env {
    virtual ~Env() = default;
    virtual void push(const Cmd &c) = 0;
    virtual void focus(bool on) = 0;
};

struct Ui {
    Model m;
    uint64_t lib_serial = 0, now = 0;
    std::string selected, hovered;
    Drag drag = Drag::none;
    std::string drag_comp;
    float sx = 0, sy = 0;
    Place start;
    Rect start_box;
    float dx = 0, dy = 0;
    bool moved = false, gesture = false;
    std::vector<Guide> guides;
    std::string settle_comp;
    Rect settle_box;
    uint64_t settle_until = 0, reveal_until = 0;
    float tool_scroll = 0;
    std::set<std::string> folded;
    std::string scroll_to;
    bool left_open = true, right_open = true;
    bool renaming = false;
    std::string rename_id, rename_text;
    enum class Menu { none, copy, add } menu = Menu::none;
    std::vector<Hit> hits, prev;
    float u = 1;
    float W = 1920, H = 1080;
    Rect left, right, bar;
};

inline thread_local Env *env_now = nullptr;
inline thread_local dl::Face *display_face = nullptr, *bold_face = nullptr;

inline dl::TextStyle style(float px, uint32_t rgba, bool bold = false, float tracking = 0)
{
    dl::TextStyle s;
    s.px = px;
    s.rgba = rgba;
    s.tracking = px * tracking;
    dl::Face *f = bold ? bold_face : display_face;
    s.face = f ? f : (bold ? display_face : bold_face);
    return s;
}

inline float width_of(const dl::TextStyle &st, std::string_view t)
{
    float w = 0, h = 0;
    dl::measure(st, t, &w, &h);
    return w;
}

inline std::string upper(std::string s)
{
    for (char &c : s)
        if (c >= 'a' && c <= 'z')
            c = char(c - 'a' + 'A');
    return s;
}

inline std::string fit(const dl::TextStyle &st, const std::string &t, float max_w)
{
    if (width_of(st, t) <= max_w)
        return t;
    std::string s = t;
    while (!s.empty() && width_of(st, s + "...") > max_w) {
        while (s.size() > 1 && (uint8_t(s.back()) & 0xc0) == 0x80)
            s.pop_back();
        s.pop_back();
    }
    return s + "...";
}

inline void text_at(dl::Frame &f, float x, float cy, const dl::TextStyle &st, std::string_view t)
{
    dl::text(f, x, cy - st.px * 0.5f, st, t);
}

inline void text_center(dl::Frame &f, const Rect &r, const dl::TextStyle &st, std::string_view t)
{
    float w = width_of(st, t);
    dl::text(f, r.cx() - w * 0.5f + st.tracking * 0.5f, r.cy() - st.px * 0.5f, st, t);
}

inline void add_hit(Ui &s, const std::string &name, const Rect &r) { s.hits.push_back({name, r}); }

inline Rect rect_xywh(float x, float y, float w, float h) { return {x, y, x + w, y + h}; }

inline bool inside(const Rect &r, float x, float y) { return r.has(x, y); }

inline void chevron(dl::Frame &f, float cx, float cy, float size, bool right, uint32_t rgba, float u)
{
    float d = right ? 1.0f : -1.0f;
    const float pts[] = {cx - d * size * 0.4f, cy - size * 0.7f, cx + d * size * 0.4f, cy,
                         cx - d * size * 0.4f, cy + size * 0.7f};
    dl::polyline(f, pts, 3, 2.2f * u, rgba, 0);
}

inline void eye(dl::Frame &f, const Rect &r, bool on, float u)
{
    float cx = r.cx(), cy = r.cy();
    if (on) {
        dl::circle(f, cx, cy, 7 * u, RED);
        dl::circle(f, cx, cy, 3 * u, TEXT);
    } else {
        dl::circle_outline(f, cx, cy, 7 * u, 1.6f * u, FAINT);
    }
}

inline void eye_glyph(dl::Frame &f, float cx, float cy, float k, bool crossed, uint32_t rgba, float u)
{
    float top[18], bottom[18];
    for (int i = 0; i < 9; i++) {
        float t = float(i) / 8.0f, x = cx - k + 2 * k * t, bulge = 4 * t * (1 - t) * k * 0.62f;
        top[2 * i] = bottom[2 * i] = x;
        top[2 * i + 1] = cy - bulge;
        bottom[2 * i + 1] = cy + bulge;
    }
    dl::polyline(f, top, 9, 1.8f * u, rgba, 0);
    dl::polyline(f, bottom, 9, 1.8f * u, rgba, 0);
    dl::circle(f, cx, cy, k * 0.3f, rgba);
    if (crossed)
        dl::line(f, cx - k * 0.85f, cy + k * 0.85f, cx + k * 0.85f, cy - k * 0.85f, 2 * u, rgba);
}

inline void icon_button(dl::Frame &f, Ui &s, const Rect &r, const char *what, bool hot, bool enabled, float u)
{
    if (hot && enabled)
        dl::rect_rounded(f, r.x0, r.y0, r.w(), r.h(), 3 * u, ROW_ACTIVE);
    uint32_t c = enabled ? (hot ? TEXT : MUTED) : 0xffffff30u;
    float cx = r.cx(), cy = r.cy(), k = 5 * u;
    std::string w = what;
    if (w == "up") {
        const float p[] = {cx - k, cy + k * 0.5f, cx, cy - k * 0.6f, cx + k, cy + k * 0.5f};
        dl::polyline(f, p, 3, 2 * u, c, 0);
    } else if (w == "down") {
        const float p[] = {cx - k, cy - k * 0.5f, cx, cy + k * 0.6f, cx + k, cy - k * 0.5f};
        dl::polyline(f, p, 3, 2 * u, c, 0);
    } else if (w == "delete") {
        dl::line(f, cx - k * 0.8f, cy - k * 0.8f, cx + k * 0.8f, cy + k * 0.8f, 2 * u, c);
        dl::line(f, cx - k * 0.8f, cy + k * 0.8f, cx + k * 0.8f, cy - k * 0.8f, 2 * u, c);
    } else if (w == "rename") {
        dl::line(f, cx - k, cy + k, cx + k * 0.8f, cy - k * 0.8f, 2.4f * u, c);
        dl::rect(f, cx - k - u, cy + k - u, 3 * u, 2 * u, c);
    } else if (w == "undo" || w == "redo") {
        float m = w == "undo" ? 1.0f : -1.0f;
        k *= 1.3f;
        const float p[] = {cx + m * k, cy + k * 0.9f,  cx + m * k, cy + k * 0.1f, cx + m * k * 0.55f, cy - k * 0.45f,
                           cx,         cy - k * 0.55f, cx - m * k, cy - k * 0.55f};
        dl::polyline(f, p, 5, 2 * u, c, 0);
        dl::line(f, cx - m * k, cy - k * 0.55f, cx - m * k * 0.35f, cy - k * 1.15f, 2 * u, c);
        dl::line(f, cx - m * k, cy - k * 0.55f, cx - m * k * 0.35f, cy + k * 0.05f, 2 * u, c);
    }
    (void)s;
}

inline void text_button(dl::Frame &f, const Rect &r, const std::string &label, bool hot, bool primary, float u)
{
    uint32_t bg = primary ? (hot ? RED_HI : RED) : (hot ? 0xffffff2au : 0xffffff14u);
    dl::rect_rounded(f, r.x0, r.y0, r.w(), r.h(), 3 * u, bg);
    dl::TextStyle st = style(14 * u, TEXT, true, 0.06f);
    text_center(f, r, st, upper(label));
}

inline Rect canvas_box(const Canvas &c, const Item &it) { return c.box(it.box[0], it.box[1], it.box[2], it.box[3]); }

inline const Item *item(const Model &m, const std::string &comp)
{
    for (const Item &it : m.items)
        if (it.comp == comp)
            return &it;
    return nullptr;
}

inline bool on_canvas(const Item &it) { return it.editable && it.place.enabled && it.has_box && !it.hidden; }

inline void cmd_hide(const std::string &comp, bool hide)
{
    Cmd c;
    c.op = Op::hide;
    c.comp = comp;
    c.a = hide ? 1 : 0;
    env_now->push(c);
}

inline void begin_rename(Ui &s, const Preset &p)
{
    s.renaming = true;
    s.rename_id = p.id;
    s.rename_text = p.name;
}

inline void finish_rename(Ui &s, bool keep)
{
    if (keep && !s.rename_text.empty()) {
        Cmd c;
        c.op = Op::rename;
        c.comp = s.rename_id;
        c.text = s.rename_text;
        env_now->push(c);
    }
    s.renaming = false;
    env_now->focus(false);
}

inline void cmd_simple(Op op, int a = 0, int b = 0, const std::string &text = {})
{
    Cmd c;
    c.op = op;
    c.a = a;
    c.b = b;
    c.text = text;
    env_now->push(c);
}

inline void begin_gesture(Ui &s)
{
    if (s.gesture)
        return;
    s.gesture = true;
    cmd_simple(Op::step, 1);
}

inline void end_gesture(Ui &s)
{
    if (!s.gesture)
        return;
    s.gesture = false;
    cmd_simple(Op::step, 0);
}

inline void cmd_place(const std::string &comp, uint8_t fields, const Place &p)
{
    Cmd c;
    c.op = Op::place;
    c.comp = comp;
    c.patch.fields = fields;
    c.patch.p = p;
    env_now->push(c);
}

struct Pointer {
    float x = -1, y = -1, wheel = 0;
    bool pressed = false, released = false, down = false, shift = false, alt = false;
};

inline void draw_panel(dl::Frame &f, const Rect &r, float u)
{
    dl::rect_rounded(f, r.x0 + 3 * u, r.y0 + 5 * u, r.w(), r.h(), 8 * u, SHADOW);
    dl::rect_gradient(f, r.x0, r.y0, r.w(), r.h(), 8 * u, PANEL_HEAD, PANEL, SWOFTY_GRADIENT_VERTICAL);
    dl::rect_rounded_outline(f, r.x0, r.y0, r.w(), r.h(), 8 * u, u, BORDER);
}

inline float header(dl::Frame &f, Ui &s, const Rect &r, const std::string &title, const std::string &sub, const char *toggle_name,
                    bool right_side, const Pointer &p, bool click, bool &open)
{
    float u = s.u;
    dl::TextStyle t = style(24 * u, TEXT, true, 0.02f);
    dl::text(f, r.x0 + 20 * u, r.y0 + 16 * u, t, upper(title));
    dl::rect(f, r.x0 + 20 * u, r.y0 + 46 * u, width_of(t, upper(title)), 3 * u, RED);
    dl::TextStyle st = style(15 * u, MUTED);
    dl::text(f, r.x0 + 20 * u, r.y0 + 56 * u, st, sub);
    Rect tg = rect_xywh(r.x1 - 40 * u, r.y0 + 16 * u, 28 * u, 28 * u);
    bool hot = inside(tg, p.x, p.y);
    dl::rect_rounded(f, tg.x0, tg.y0, tg.w(), tg.h(), 4 * u, hot ? ROW_ACTIVE : ROW_HOVER);
    chevron(f, tg.cx(), tg.cy(), 9 * u, right_side, hot ? TEXT : MUTED, u);
    add_hit(s, toggle_name, tg);
    if (click && hot)
        open = false;
    float y = r.y0 + 84 * u;
    dl::rect(f, r.x0 + 12 * u, y, r.w() - 24 * u, u, LINE);
    return y + 6 * u;
}

inline void collapsed_tab(dl::Frame &f, Ui &s, const Rect &r, const std::string &title, const char *toggle_name, bool right_side,
                          const Pointer &p)
{
    float u = s.u;
    bool hot = inside(r, p.x, p.y);
    dl::rect_rounded(f, r.x0 + 2 * u, r.y0 + 4 * u, r.w(), r.h(), 5 * u, SHADOW);
    dl::rect_rounded(f, r.x0, r.y0, r.w(), r.h(), 5 * u, hot ? PANEL_HEAD : PANEL);
    dl::rect(f, r.x0 + 4 * u, r.y0, r.w() - 8 * u, 3 * u, RED);
    dl::TextStyle t = style(15 * u, TEXT, true, 0.1f);
    float tw = width_of(t, upper(title));
    if (right_side) {
        chevron(f, r.x0 + 18 * u, r.cy(), 8 * u, false, MUTED, u);
        text_at(f, r.x0 + 34 * u, r.cy(), t, upper(title));
    } else {
        text_at(f, r.x0 + 16 * u, r.cy(), t, upper(title));
        chevron(f, r.x0 + 26 * u + tw, r.cy(), 8 * u, true, MUTED, u);
    }
    add_hit(s, toggle_name, r);
}

inline void draw_tabs(dl::Frame &f, Ui &s, const Pointer &p, bool click)
{
    float u = s.u;
    dl::TextStyle tab = style(17 * u, TEXT, true, 0.08f);
    dl::TextStyle title = style(17 * u, TEXT, true, 0.12f);
    std::string head = "HUD EDITOR";
    float pad = 22 * u, h = 48 * u, y = 18 * u, btn = 40 * u;
    float total = width_of(title, head) + pad * 2 + 10 * u + btn * 2 + 14 * u;
    std::array<float, PROFILES> widths{};
    for (int i = 0; i < PROFILES; i++) {
        widths[size_t(i)] = width_of(tab, kProfiles[i].label) + pad * 2;
        total += widths[size_t(i)];
    }
    float x = (s.W - total) * 0.5f;
    s.bar = rect_xywh(x, y, total, h);
    dl::rect_rounded(f, x + 3 * u, y + 5 * u, total, h, 8 * u, SHADOW);
    dl::rect_gradient(f, x, y, total, h, 8 * u, PANEL_HEAD, PANEL, SWOFTY_GRADIENT_VERTICAL);
    dl::rect_rounded_outline(f, x, y, total, h, 8 * u, u, BORDER);
    float tw = width_of(title, head);
    Rect pill = rect_xywh(x + 8 * u, y + 8 * u, tw + 28 * u, h - 16 * u);
    dl::rect_rounded(f, pill.x0, pill.y0, pill.w(), pill.h(), 4 * u, RED);
    text_center(f, pill, title, head);
    x += width_of(title, head) + pad * 2 + 10 * u;
    for (int i = 0; i < PROFILES; i++) {
        Rect r = rect_xywh(x, y, widths[size_t(i)], h);
        bool active = s.m.profile == i, exists = s.m.layout_of[size_t(i)] >= 0, hot = inside(r, p.x, p.y) && exists;
        if (active) {
            dl::rect_rounded(f, r.x0 + 4 * u, r.y0 + 6 * u, r.w() - 8 * u, r.h() - 12 * u, 4 * u, ROW_ACTIVE);
            dl::rect(f, r.x0 + pad, r.y1 - 13 * u, r.w() - pad * 2, 3 * u, RED);
        } else if (hot) {
            dl::rect_rounded(f, r.x0 + 4 * u, r.y0 + 6 * u, r.w() - 8 * u, r.h() - 12 * u, 4 * u, ROW_HOVER);
            dl::rect_rounded_outline(f, r.x0 + 4 * u, r.y0 + 6 * u, r.w() - 8 * u, r.h() - 12 * u, 4 * u, 1.5f * u, HOT_BORDER);
        }
        dl::TextStyle st = tab;
        st.rgba = active ? TEXT : exists ? (hot ? TEXT : MUTED) : FAINT;
        text_center(f, r, st, kProfiles[i].label);
        add_hit(s, std::string("tab.") + kProfiles[i].layout, r);
        if (click && hot && !active)
            cmd_simple(Op::profile, i);
        x += widths[size_t(i)];
    }
    dl::rect(f, x + 2 * u, y + 12 * u, u, h - 24 * u, LINE);
    x += 6 * u;
    struct Step {
        const char *name, *icon, *tip;
        size_t count;
        Op op;
    };
    for (const Step &st : {Step{"button.undo", "undo", "UNDO  CTRL+Z", s.m.undo, Op::undo},
                           Step{"button.redo", "redo", "REDO  CTRL+Y", s.m.redo, Op::redo}}) {
        Rect r = rect_xywh(x, y + 6 * u, btn, h - 12 * u);
        bool enabled = st.count > 0, hot = inside(r, p.x, p.y);
        icon_button(f, s, r, st.icon, hot, enabled, u);
        add_hit(s, st.name, r);
        if (hot && s.drag == Drag::none) {
            dl::TextStyle ts = style(12 * u, enabled ? TEXT : MUTED, true, 0.1f);
            float tw = width_of(ts, st.tip) + 20 * u;
            Rect tip = rect_xywh(r.cx() - tw * 0.5f, s.bar.y1 + 8 * u, tw, 26 * u);
            dl::rect_rounded(f, tip.x0, tip.y0, tip.w(), tip.h(), 4 * u, PANEL_HEAD);
            dl::rect_rounded_outline(f, tip.x0, tip.y0, tip.w(), tip.h(), 4 * u, u, BORDER);
            text_center(f, tip, ts, st.tip);
        }
        if (click && hot && enabled) {
            cmd_simple(st.op);
            s.settle_until = 0;
        }
        x += btn;
    }
}

struct Group {
    Source source;
    std::vector<const Item *> items;
    size_t on = 0, hidden = 0;
};

// The elements by who put them on the HUD: the game's own first, then each addon's by name. In a group the elements on the
// HUD come before those off it.
inline std::vector<Group> groups(const Model &m)
{
    std::vector<Group> out;
    for (const Item &it : m.items) {
        if (!it.editable)
            continue;
        auto g = std::find_if(out.begin(), out.end(), [&](const Group &x) { return x.source.id == it.source.id; });
        if (g == out.end())
            g = out.insert(out.end(), Group{it.source, {}});
        g->items.push_back(&it);
        g->on += it.place.enabled;
        g->hidden += it.place.enabled && it.hidden;
    }
    for (Group &g : out)
        std::stable_partition(g.items.begin(), g.items.end(), [](const Item *it) { return it->place.enabled; });
    std::sort(out.begin(), out.end(), [](const Group &a, const Group &b) {
        if (a.source.id.empty() != b.source.id.empty())
            return a.source.id.empty();
        std::string x = upper(a.source.name), y = upper(b.source.name);
        return x != y ? x < y : a.source.id < b.source.id;
    });
    return out;
}

inline std::string group_id(const Group &g) { return g.source.id.empty() ? "game" : g.source.id; }

inline void group_row(dl::Frame &f, Ui &s, const Group &g, const Rect &rr, const Pointer &p, bool hot, bool click, bool visible)
{
    float u = s.u;
    std::string id = group_id(g);
    bool folded = s.folded.count(id) != 0;
    Rect eye = rect_xywh(rr.x1 - 30 * u, rr.y0, 26 * u, rr.h());
    bool eye_hot = hot && g.on && inside(eye, p.x, p.y), all_hidden = g.on && g.hidden == g.on;
    dl::rect(f, rr.x0 + 4 * u, rr.y0, rr.w() - 8 * u, u, LINE);
    if (folded)
        chevron(f, rr.x0 + 14 * u, rr.cy(), 7 * u, true, hot ? TEXT : MUTED, u);
    else
        icon_button(f, s, rect_xywh(rr.x0 + 6 * u, rr.cy() - 8 * u, 16 * u, 16 * u), "down", false, true, u);
    dl::TextStyle count = style(13 * u, MUTED);
    std::string n = std::to_string(g.on) + " of " + std::to_string(g.items.size());
    float nx = eye.x0 - 8 * u - width_of(count, n);
    text_at(f, nx, rr.cy(), count, n);
    dl::TextStyle name = style(16 * u, TEXT, true, 0.03f);
    text_at(f, rr.x0 + 30 * u, rr.cy(), name, fit(name, g.source.id.empty() ? "F1 25" : g.source.name, nx - rr.x0 - 40 * u));
    if (g.on)
        eye_glyph(f, eye.cx(), eye.cy(), 8 * u, all_hidden, eye_hot ? TEXT : all_hidden ? FAINT : MUTED, u);
    if (visible) {
        if (g.on)
            add_hit(s, "group.eye." + id, eye);
        add_hit(s, "group." + id, rr);
    }
    if (!click || !hot)
        return;
    if (eye_hot) {
        for (const Item *it : g.items)
            if (it->place.enabled && it->hidden == all_hidden)
                cmd_hide(it->comp, !all_hidden);
    } else if (folded) {
        s.folded.erase(id);
    } else {
        s.folded.insert(id);
    }
}

inline void element_row(dl::Frame &f, Ui &s, const Item &it, const Rect &rr, const Pointer &p, bool hot, bool click, bool visible)
{
    float u = s.u;
    bool off = !it.place.enabled, dragging = s.drag == Drag::toolbox && s.drag_comp == it.comp;
    bool selected = !off && s.selected == it.comp;
    Rect eye = rect_xywh(rr.x1 - 30 * u, rr.y0, 26 * u, rr.h());
    bool eye_hot = hot && !off && inside(eye, p.x, p.y);
    if (hot || dragging || selected || (!off && s.hovered == it.comp))
        dl::rect_rounded(f, rr.x0, rr.y0, rr.w(), rr.h(), 4 * u, dragging || selected ? ROW_ACTIVE : ROW_HOVER);
    if (selected)
        dl::rect(f, rr.x0, rr.y0 + 4 * u, 3 * u, rr.h() - 8 * u, RED);
    if (off)
        for (int gy = 0; gy < 3; gy++)
            for (int gx = 0; gx < 2; gx++)
                dl::circle(f, rr.x0 + 14 * u + float(gx) * 6 * u, rr.cy() - 6 * u + float(gy) * 6 * u, 1.6f * u,
                           hot ? TEXT : FAINT);
    else
        eye_glyph(f, eye.cx(), eye.cy(), 8 * u, it.hidden, eye_hot ? TEXT : it.hidden ? FAINT : MUTED, u);
    dl::TextStyle st = style(16 * u, hot || selected ? TEXT : off || it.hidden ? FAINT : 0xe2e3eaffu);
    text_at(f, rr.x0 + 30 * u, rr.cy(), st, fit(st, it.label, rr.w() - (off ? 40 : 66) * u));
    if (visible) {
        if (!off)
            add_hit(s, "eye." + it.comp, eye);
        add_hit(s, (off ? "toolbox." : it.hidden ? "hidden." : "list.") + it.comp, rr);
    }
    if (!click || !hot)
        return;
    if (off) {
        s.drag = Drag::toolbox;
        s.drag_comp = it.comp;
        s.sx = p.x;
        s.sy = p.y;
        s.moved = false;
    } else if (it.hidden) {
        cmd_hide(it.comp, false);
        s.selected = it.comp;
        s.reveal_until = s.now + REVEAL_MS;
    } else if (eye_hot) {
        cmd_hide(it.comp, true);
        if (selected)
            s.selected.clear();
    } else {
        s.selected = it.comp;
    }
}

inline void draw_toolbox(dl::Frame &f, Ui &s, const Pointer &p, bool click, bool removing)
{
    float u = s.u;
    if (!s.left_open) {
        Rect r = rect_xywh(20 * u, 84 * u, 150 * u, 40 * u);
        s.left = r;
        collapsed_tab(f, s, r, "Layers", "toggle.toolbox", false, p);
        if (click && inside(r, p.x, p.y))
            s.left_open = true;
        return;
    }
    Rect r = rect_xywh(20 * u, 84 * u, 350 * u, s.H - 84 * u - 120 * u);
    s.left = r;
    draw_panel(f, r, u);
    if (removing)
        dl::rect_rounded_outline(f, r.x0, r.y0, r.w(), r.h(), 6 * u, 3 * u, RED_HI);
    auto list_groups = groups(s.m);
    size_t on = 0, off = 0, hidden = 0;
    for (const Group &g : list_groups) {
        on += g.on;
        off += g.items.size() - g.on;
        hidden += g.hidden;
    }
    std::string sub = std::to_string(on) + " on the HUD";
    if (hidden)
        sub += ", " + std::to_string(hidden) + " hidden here";
    if (off)
        sub += ", " + std::to_string(off) + " off";
    float y = header(f, s, r, "Layers", sub, "toggle.toolbox", false, p, click, s.left_open);
    add_hit(s, "panel.toolbox", r);
    Rect list = {r.x0 + 8 * u, y, r.x1 - 12 * u, r.y1 - 10 * u};
    if (removing) {
        dl::TextStyle st = style(18 * u, RED_HI, true, 0.08f);
        text_center(f, list, st, "DROP TO REMOVE");
        return;
    }
    struct Row {
        const Group *group;
        const Item *item;
    };
    float row = 36 * u;
    std::vector<Row> rows;
    size_t reveal = size_t(-1);
    for (const Group &g : list_groups) {
        bool here = false;
        for (const Item *it : g.items)
            here = here || (!s.scroll_to.empty() && it->comp == s.scroll_to);
        if (here)
            s.folded.erase(group_id(g));
        rows.push_back({&g, nullptr});
        if (s.folded.count(group_id(g)))
            continue;
        for (const Item *it : g.items) {
            if (here && it->comp == s.scroll_to)
                reveal = rows.size();
            rows.push_back({&g, it});
        }
    }
    s.scroll_to.clear();
    float max_scroll = std::max(0.0f, float(rows.size()) * row - list.h());
    if (reveal != size_t(-1)) {
        float top = float(reveal) * row;
        if (top < s.tool_scroll || top + row > s.tool_scroll + list.h())
            s.tool_scroll = top - list.h() * 0.4f;
    }
    if (inside(list, p.x, p.y) && p.wheel != 0)
        s.tool_scroll -= p.wheel * row * 2;
    s.tool_scroll = std::clamp(s.tool_scroll, 0.0f, max_scroll);
    size_t first = 0, count = 0;
    visible_rows(rows.size(), row, list.h(), s.tool_scroll, first, count);
    dl::push_clip(f, list.x0, list.y0, list.w(), list.h());
    for (size_t i = first; i < first + count && i < rows.size(); i++) {
        Rect rr = rect_xywh(list.x0, list.y0 + float(i) * row - s.tool_scroll, list.w(), row - 2 * u);
        bool visible = rr.cy() > list.y0 && rr.cy() < list.y1;
        bool hot = inside(rr, p.x, p.y) && inside(list, p.x, p.y) && s.drag == Drag::none;
        if (rows[i].item)
            element_row(f, s, *rows[i].item, rr, p, hot, click, visible);
        else
            group_row(f, s, *rows[i].group, rr, p, hot, click, visible);
    }
    dl::pop_clip(f);
    if (max_scroll > 0) {
        float th = list.h() * list.h() / (list.h() + max_scroll);
        float ty = list.y0 + (list.h() - th) * (s.tool_scroll / max_scroll);
        dl::rect_rounded(f, r.x1 - 9 * u, ty, 3 * u, th, 1.5f * u, 0xffffff40u);
    }
}

inline void slider(dl::Frame &f, Ui &s, const Pointer &p, bool click, const char *name, const char *label, float value, float lo,
                   float hi, const std::string &readout, float x, float y, float w, Drag kind)
{
    float u = s.u;
    dl::TextStyle st = style(14 * u, MUTED, true, 0.08f);
    dl::text(f, x, y, st, label);
    dl::TextStyle rv = style(14 * u, TEXT, true);
    dl::text(f, x + w - width_of(rv, readout), y, rv, readout);
    Rect track = rect_xywh(x, y + 24 * u, w, 18 * u);
    float k = std::clamp((value - lo) / (hi - lo), 0.0f, 1.0f);
    dl::rect_rounded(f, track.x0, track.cy() - 2 * u, track.w(), 4 * u, 2 * u, 0xffffff26u);
    dl::rect_rounded(f, track.x0, track.cy() - 2 * u, track.w() * k, 4 * u, 2 * u, RED);
    bool hot = inside(track, p.x, p.y) || s.drag == kind;
    dl::circle(f, track.x0 + track.w() * k, track.cy(), (hot ? 8 : 7) * u, TEXT);
    add_hit(s, name, track);
    if (click && inside(track, p.x, p.y)) {
        s.drag = kind;
        begin_gesture(s);
    }
}

inline float slider_value(const Rect &track, float x, float lo, float hi)
{
    return lo + (hi - lo) * std::clamp((x - track.x0) / track.w(), 0.0f, 1.0f);
}

inline const Rect *hit_rect(const Ui &s, const std::string &name)
{
    for (const Hit &h : s.prev)
        if (h.name == name)
            return &h.r;
    return nullptr;
}

inline void draw_layers(dl::Frame &f, Ui &s, const Pointer &p, bool click)
{
    float u = s.u;
    if (!s.right_open) {
        Rect r = rect_xywh(s.W - 20 * u - 140 * u, 84 * u, 140 * u, 40 * u);
        s.right = r;
        collapsed_tab(f, s, r, "Presets", "toggle.layers", true, p);
        if (click && inside(r, p.x, p.y))
            s.right_open = true;
        return;
    }
    Rect r = rect_xywh(s.W - 20 * u - 350 * u, 84 * u, 350 * u, s.H - 84 * u - 120 * u);
    s.right = r;
    draw_panel(f, r, u);
    int prof = s.m.profile;
    std::string sub = prof >= 0 ? std::string("Stack for ") + kProfiles[prof].label + " - top wins" : "No session layout";
    float y = header(f, s, r, "Presets", sub, "toggle.layers", true, p, click && s.menu == Ui::Menu::none, s.right_open);
    add_hit(s, "panel.layers", r);
    if (prof < 0)
        return;
    const Profile &pr = s.m.lib.profiles[size_t(prof)];
    float x0 = r.x0 + 10 * u, x1 = r.x1 - 10 * u;
    dl::TextStyle name = style(16 * u, TEXT);
    dl::TextStyle small = style(13 * u, MUTED);
    bool menu_open = s.menu != Ui::Menu::none;
    auto clickable = [&](const Rect &rr) { return click && !menu_open && inside(rr, p.x, p.y); };

    if (!pr.edits.empty()) {
        Rect er = {x0, y + 4 * u, x1, y + 72 * u};
        dl::rect_rounded(f, er.x0, er.y0, er.w(), er.h(), 4 * u, 0xe1060026u);
        dl::rect(f, er.x0, er.y0, 3 * u, er.h(), RED);
        dl::TextStyle t = style(15 * u, TEXT, true, 0.06f);
        dl::text(f, er.x0 + 14 * u, er.y0 + 8 * u, t, "UNSAVED EDITS");
        std::string n = std::to_string(pr.edits.size()) + (pr.edits.size() == 1 ? " element" : " elements");
        dl::text(f, er.x1 - 12 * u - width_of(small, n), er.y0 + 10 * u, small, n);
        Rect save = rect_xywh(er.x0 + 14 * u, er.y0 + 36 * u, 170 * u, 28 * u);
        Rect clear = rect_xywh(save.x1 + 8 * u, save.y0, er.x1 - 12 * u - save.x1 - 8 * u, 28 * u);
        text_button(f, save, "Save as preset", inside(save, p.x, p.y), true, u);
        text_button(f, clear, "Discard", inside(clear, p.x, p.y), false, u);
        add_hit(s, "edits.save", save);
        add_hit(s, "edits.clear", clear);
        if (clickable(save))
            cmd_simple(Op::save_edits, 0, 0, pretty(kProfiles[prof].layout) + " preset");
        if (clickable(clear))
            cmd_simple(Op::clear_edits);
        y = er.y1 + 8 * u;
    }

    float row = 44 * u;
    for (size_t k = pr.layers.size(); k-- > 0;) {
        const Layer &l = pr.layers[k];
        const Preset *ps = find(s.m.lib, l.preset);
        if (!ps)
            continue;
        Rect rr = {x0, y, x1, y + row - 4 * u};
        bool hot = inside(rr, p.x, p.y) && !menu_open;
        bool editing = s.renaming && s.rename_id == ps->id;
        dl::rect_rounded(f, rr.x0, rr.y0, rr.w(), rr.h(), 4 * u, hot || editing ? ROW_ACTIVE : ROW_HOVER);
        Rect ey = rect_xywh(rr.x0 + 6 * u, rr.y0, 30 * u, rr.h());
        eye(f, ey, l.on, u);
        std::string base = "layer." + std::to_string(k);
        add_hit(s, base + ".eye", ey);
        add_hit(s, base + ".row", rr);
        float bw = 26 * u, bx = rr.x1 - 4 * u - bw * 4;
        Rect up = rect_xywh(bx, rr.y0 + (rr.h() - bw) * 0.5f, bw, bw), down = up.moved(bw, 0), ren = down.moved(bw, 0),
             del = ren.moved(bw, 0);
        bool can_up = k + 1 < pr.layers.size(), can_down = k > 0;
        icon_button(f, s, up, "up", inside(up, p.x, p.y), can_up, u);
        icon_button(f, s, down, "down", inside(down, p.x, p.y), can_down, u);
        icon_button(f, s, ren, "rename", inside(ren, p.x, p.y), true, u);
        icon_button(f, s, del, "delete", inside(del, p.x, p.y), true, u);
        add_hit(s, base + ".up", up);
        add_hit(s, base + ".down", down);
        add_hit(s, base + ".rename", ren);
        add_hit(s, base + ".delete", del);
        float tx = ey.x1 + 4 * u, tw = bx - tx - 6 * u;
        if (editing) {
            Rect field = {tx - 4 * u, rr.y0 + 6 * u, bx - 4 * u, rr.y1 - 6 * u};
            dl::rect_rounded(f, field.x0, field.y0, field.w(), field.h(), 3 * u, 0x000000a0u);
            dl::rect_rounded_outline(f, field.x0, field.y0, field.w(), field.h(), 3 * u, 1.5f * u, RED);
            std::string shown = s.rename_text;
            while (!shown.empty() && width_of(name, shown) > tw - 10 * u)
                shown.erase(shown.begin());
            text_at(f, tx, rr.cy(), name, shown);
            if ((s.now / 500) % 2 == 0)
                dl::rect(f, tx + width_of(name, shown) + 2 * u, rr.cy() - 9 * u, 1.5f * u, 18 * u, TEXT);
        } else {
            dl::TextStyle st = name;
            st.rgba = l.on ? TEXT : FAINT;
            text_at(f, tx, rr.cy(), st, fit(st, ps->name, tw));
        }
        if (clickable(ey))
            cmd_simple(Op::toggle_layer, int(k));
        else if (clickable(up) && can_up)
            cmd_simple(Op::move_layer, int(k), 1);
        else if (clickable(down) && can_down)
            cmd_simple(Op::move_layer, int(k), -1);
        else if (clickable(ren))
            begin_rename(s, *ps);
        else if (clickable(del))
            cmd_simple(Op::remove_layer, int(k));
        y += row;
        if (y > r.y1 - 300 * u)
            break;
    }
    Rect base_row = {x0, y, x1, y + row - 4 * u};
    dl::rect_rounded(f, base_row.x0, base_row.y0, base_row.w(), base_row.h(), 4 * u, 0xffffff0au);
    dl::rect(f, base_row.x0 + 14 * u, base_row.cy() - 7 * u, 14 * u, 14 * u, FAINT);
    dl::TextStyle bs = name;
    bs.rgba = MUTED;
    text_at(f, base_row.x0 + 40 * u, base_row.cy(), bs, s.m.saved[size_t(prof)] ? "Saved HUD" : "Game default");
    dl::TextStyle tag = style(12 * u, FAINT, true, 0.1f);
    dl::text(f, base_row.x1 - 12 * u - width_of(tag, "BASE"), base_row.cy() - 6 * u, tag, "BASE");
    add_hit(s, "layer.base", base_row);
    y = base_row.y1 + 12 * u;

    Rect add = rect_xywh(x0, y, (x1 - x0 - 8 * u) * 0.5f, 32 * u);
    Rect copy = rect_xywh(add.x1 + 8 * u, y, add.w(), 32 * u);
    text_button(f, add, "+ Add preset", inside(add, p.x, p.y), false, u);
    text_button(f, copy, "Copy from...", inside(copy, p.x, p.y), false, u);
    add_hit(s, "button.add", add);
    add_hit(s, "button.copy", copy);
    bool opened_now = false;
    if (click && inside(add, p.x, p.y)) {
        s.menu = s.menu == Ui::Menu::add ? Ui::Menu::none : Ui::Menu::add;
        opened_now = true;
    }
    if (click && inside(copy, p.x, p.y)) {
        s.menu = s.menu == Ui::Menu::copy ? Ui::Menu::none : Ui::Menu::copy;
        opened_now = true;
    }
    y = add.y1 + 14 * u;

    const Item *sel = item(s.m, s.selected);
    if (sel && sel->place.enabled && !sel->hidden) {
        dl::rect(f, r.x0 + 12 * u, y, r.w() - 24 * u, u, LINE);
        y += 12 * u;
        dl::TextStyle h = style(13 * u, MUTED, true, 0.12f);
        dl::text(f, x0 + 4 * u, y, h,
                 fit(h, sel->source.id.empty() ? "SELECTED" : "FROM " + upper(sel->source.name), x1 - x0 - 8 * u));
        dl::TextStyle nm = style(19 * u, TEXT, true, 0.04f);
        dl::text(f, x0 + 4 * u, y + 20 * u, nm, fit(nm, upper(sel->label), x1 - x0 - 8 * u));
        y += 54 * u;
        Place pl = sel->place;
        slider(f, s, p, click && !menu_open, "slider.opacity", "OPACITY", pl.opacity, 0, 1,
               std::to_string(int(std::lround(pl.opacity * 100))) + "%", x0 + 4 * u, y, x1 - x0 - 8 * u, Drag::opacity);
        y += 54 * u;
        slider(f, s, p, click && !menu_open, "slider.scale", "SIZE", pl.scale, 0.5f, 2,
               std::to_string(int(std::lround(pl.scale * 100))) + "%", x0 + 4 * u, y, x1 - x0 - 8 * u, Drag::scale_slider);
        y += 54 * u;
        Rect rm = rect_xywh(x0 + 4 * u, y, x1 - x0 - 8 * u, 30 * u);
        text_button(f, rm, "Remove from HUD", inside(rm, p.x, p.y), false, u);
        add_hit(s, "inspector.remove", rm);
        if (clickable(rm)) {
            Place q = pl;
            q.enabled = false;
            cmd_place(sel->comp, SHOWN, q);
            s.selected.clear();
        }
    } else {
        dl::TextStyle hint = style(14 * u, FAINT);
        hint.max_width = x1 - x0 - 8 * u;
        hint.line_height = 1.35f;
        dl::text(f, x0 + 4 * u, y, hint,
                 "Click an element to select it. Drag to move, drag a corner or scroll to resize, Shift+scroll for "
                 "opacity. The eye hides it here so you can work under it. Delete or drag it onto the layers to take it "
                 "off the HUD. Ctrl+Z undoes, Ctrl+Y redoes.");
    }

    if (s.menu != Ui::Menu::none) {
        std::vector<std::pair<std::string, std::string>> rows;
        if (s.menu == Ui::Menu::copy) {
            for (int i = 0; i < PROFILES; i++)
                if (i != prof && s.m.layout_of[size_t(i)] >= 0)
                    rows.push_back({std::string("menu.copy.") + kProfiles[i].layout, kProfiles[i].label});
        } else {
            for (const Preset &ps : s.m.lib.presets) {
                bool in = false;
                for (const Layer &l : pr.layers)
                    in = in || l.preset == ps.id;
                if (!in)
                    rows.push_back({"menu.add." + ps.id, ps.name});
            }
            if (rows.empty())
                rows.push_back({"", "No other presets saved yet"});
        }
        const Rect &anchor = s.menu == Ui::Menu::copy ? copy : add;
        float mh = float(rows.size()) * 34 * u + 8 * u;
        Rect mr = {anchor.x0, anchor.y1 + 4 * u, anchor.x1 + (s.menu == Ui::Menu::add ? anchor.w() + 8 * u : 0),
                   anchor.y1 + 4 * u + mh};
        if (s.menu == Ui::Menu::copy)
            mr = {anchor.x0 - anchor.w() - 8 * u, mr.y0, anchor.x1, mr.y1};
        dl::rect_rounded(f, mr.x0 + 2 * u, mr.y0 + 4 * u, mr.w(), mr.h(), 5 * u, SHADOW);
        dl::rect_rounded(f, mr.x0, mr.y0, mr.w(), mr.h(), 5 * u, PANEL_HEAD);
        dl::rect_rounded_outline(f, mr.x0, mr.y0, mr.w(), mr.h(), 5 * u, u, LINE);
        float my = mr.y0 + 4 * u;
        bool chosen = false;
        for (auto &[id, label] : rows) {
            Rect ir = {mr.x0 + 4 * u, my, mr.x1 - 4 * u, my + 32 * u};
            bool hot = !id.empty() && inside(ir, p.x, p.y);
            if (hot)
                dl::rect_rounded(f, ir.x0, ir.y0, ir.w(), ir.h(), 3 * u, ROW_ACTIVE);
            dl::TextStyle st = style(15 * u, id.empty() ? FAINT : TEXT);
            text_at(f, ir.x0 + 12 * u, ir.cy(), st, fit(st, label, ir.w() - 20 * u));
            if (!id.empty())
                add_hit(s, id, ir);
            if (click && hot && !opened_now) {
                chosen = true;
                if (s.menu == Ui::Menu::copy)
                    cmd_simple(Op::copy_from, profile_of(id.substr(10)));
                else
                    cmd_simple(Op::add_layer, 0, 0, id.substr(9));
            }
            my += 34 * u;
        }
        if (click && !opened_now && (chosen || !inside(mr, p.x, p.y)))
            s.menu = Ui::Menu::none;
    }
}

inline void draw_note(dl::Frame &f, Ui &s, uint64_t now)
{
    if (s.m.note.empty() || now - s.m.note_at > NOTE_MS)
        return;
    float u = s.u;
    float a = std::clamp(float(NOTE_MS - (now - s.m.note_at)) / 400.0f, 0.0f, 1.0f);
    dl::push_opacity(f, a);
    dl::TextStyle st = style(17 * u, TEXT);
    float w = width_of(st, s.m.note) + 48 * u;
    Rect r = rect_xywh((s.W - w) * 0.5f, s.H - 150 * u, w, 44 * u);
    dl::rect_rounded(f, r.x0 + 2 * u, r.y0 + 4 * u, r.w(), r.h(), 6 * u, SHADOW);
    dl::rect_rounded(f, r.x0, r.y0, r.w(), r.h(), 6 * u, PANEL_HEAD);
    dl::rect(f, r.x0, r.y0 + 8 * u, 4 * u, r.h() - 16 * u, RED);
    text_center(f, r, st, s.m.note);
    dl::pop_opacity(f);
}

// The eye that hides the selected element from the canvas: inside the box's top right corner, clear of the resize
// handle, or just right of that corner when the box is too small to hold it.
inline Rect eye_rect(const Ui &s, const Rect &b)
{
    float u = s.u, e = 26 * u;
    if (b.w() >= 3 * e && b.h() >= 2 * e)
        return rect_xywh(b.x1 - 10 * u - e, b.y0 + 10 * u, e, e);
    return rect_xywh(b.x1 + 10 * u, b.y0, e, e);
}

inline void draw_selection(dl::Frame &f, Ui &s, const Pointer &p, const Rect &b, const Item &it, bool selected, bool hovered)
{
    float u = s.u;
    if (!selected) {
        dl::rect_outline(f, b.x0, b.y0, b.w(), b.h(), hovered ? 1.5f * u : u, hovered ? OUTLINE_HOVER : OUTLINE);
        if (hovered) {
            dl::TextStyle st = style(14 * u, TEXT, true, 0.06f);
            dl::TextStyle by = style(12 * u, MUTED, true, 0.04f);
            std::string t = upper(it.label), from = upper(it.source.name);
            float tw = width_of(st, t), w = tw + 16 * u + (from.empty() ? 0 : width_of(by, from) + 10 * u);
            float ty = b.y0 - 24 * u < 70 * u ? b.y1 + 2 * u : b.y0 - 24 * u;
            dl::rect_rounded(f, b.x0, ty, w, 22 * u, 2 * u, 0x000000c0u);
            text_at(f, b.x0 + 8 * u, ty + 11 * u, st, t);
            if (!from.empty())
                text_at(f, b.x0 + 18 * u + tw, ty + 11 * u, by, from);
        }
        return;
    }
    dl::rect_outline(f, b.x0 - u, b.y0 - u, b.w() + 2 * u, b.h() + 2 * u, 2.5f * u, RED);
    float hs = 10 * u;
    const float corners[4][2] = {{b.x0, b.y0}, {b.x1, b.y0}, {b.x0, b.y1}, {b.x1, b.y1}};
    for (auto &c : corners) {
        dl::rect(f, c[0] - hs * 0.5f, c[1] - hs * 0.5f, hs, hs, TEXT);
        dl::rect_outline(f, c[0] - hs * 0.5f, c[1] - hs * 0.5f, hs, hs, 2 * u, RED);
    }
    dl::TextStyle st = style(14 * u, TEXT, true, 0.06f);
    std::string t = upper(it.label);
    std::string info = "SIZE " + std::to_string(int(std::lround(it.place.scale * 100))) + "%   OPACITY " +
                       std::to_string(int(std::lround(it.place.opacity * 100))) + "%";
    dl::TextStyle si = style(12 * u, 0xffffffccu, true, 0.04f);
    float w = width_of(st, t) + 20 * u, wi = width_of(si, info) + 16 * u;
    float ty = b.y0 - 28 * u < 70 * u ? b.y1 + 6 * u : b.y0 - 28 * u;
    dl::rect(f, b.x0 - u, ty, w, 24 * u, RED);
    text_at(f, b.x0 + 9 * u, ty + 12 * u, st, t);
    dl::rect(f, b.x0 - u + w, ty, wi, 24 * u, 0x000000d0u);
    text_at(f, b.x0 + w + 7 * u, ty + 12 * u, si, info);
    Rect eye = eye_rect(s, b);
    bool eye_hot = inside(eye, p.x, p.y) && s.drag == Drag::none;
    dl::rect_rounded(f, eye.x0, eye.y0, eye.w(), eye.h(), 4 * u, eye_hot ? RED : 0x000000c8u);
    eye_glyph(f, eye.cx(), eye.cy(), 8 * u, false, TEXT, u);
    add_hit(s, "hide." + it.comp, eye);
    add_hit(s, "handle.br", rect_xywh(b.x1 - hs, b.y1 - hs, hs * 2, hs * 2));
    add_hit(s, "handle.tl", rect_xywh(b.x0 - hs, b.y0 - hs, hs * 2, hs * 2));
}

inline void frame(Ui &s, Env &env, dl::Frame &f, const hud::input::Snapshot &in, uint64_t now, dl::Face *display, dl::Face *bold)
{
    env_now = &env;
    display_face = display;
    bold_face = bold;
    s.now = now;
    Pointer p;
    p.x = in.x;
    p.y = in.y;
    p.wheel = in.wheel;
    p.pressed = in.pressed & SWOFTY_MOUSE_LEFT;
    p.released = in.released & SWOFTY_MOUSE_LEFT;
    p.down = in.buttons & SWOFTY_MOUSE_LEFT;
    p.shift = hud::input::bit(in.keys_down, K_SHIFT);
    p.alt = hud::input::bit(in.keys_down, K_ALT);

    dl::reset_state(f);
    s.W = f.width;
    s.H = f.height;
    s.u = s.H / 1080.0f;
    float u = s.u;
    s.prev = std::move(s.hits);
    s.hits.clear();
    Canvas canvas{s.W, s.H};

    if (s.renaming) {
        for (uint32_t c : in.chars)
            if (c >= 0x20 && c < 0x7f && s.rename_text.size() < 40)
                s.rename_text += char(c);
        if (hud::input::bit(in.keys_pressed, K_BACKSPACE) && !s.rename_text.empty())
            s.rename_text.pop_back();
        if (hud::input::bit(in.keys_pressed, K_ENTER))
            finish_rename(s, true);
        else if (hud::input::bit(in.keys_pressed, K_ESCAPE))
            finish_rename(s, false);
    }

    bool ctrl = hud::input::bit(in.keys_down, K_CONTROL);
    if (!s.renaming && s.drag == Drag::none && ctrl) {
        bool z = hud::input::bit(in.keys_pressed, K_Z), y = hud::input::bit(in.keys_pressed, K_Y);
        bool undo = z && !p.shift && s.m.undo > 0, redo = (y || (z && p.shift)) && s.m.redo > 0;
        if (undo || redo) {
            cmd_simple(undo ? Op::undo : Op::redo);
            s.settle_until = 0;
        }
    }

    std::vector<Rect> boxes;
    std::vector<const Item *> placed;
    for (const Item &it : s.m.items) {
        if (!on_canvas(it))
            continue;
        Rect b = canvas_box(canvas, it);
        bool dragging = (s.drag == Drag::move || s.drag == Drag::scale) && s.drag_comp == it.comp;
        if (dragging && s.drag == Drag::move)
            b = s.start_box.moved(s.dx, s.dy);
        else if (!dragging && s.settle_comp == it.comp && now < s.settle_until)
            b = s.settle_box;
        boxes.push_back(b);
        placed.push_back(&it);
    }
    if (!s.selected.empty()) {
        const Item *sel = item(s.m, s.selected);
        bool revealing = sel && sel->hidden && now < s.reveal_until;
        if (!sel || !sel->place.enabled || (sel->hidden && !revealing))
            s.selected.clear();
    }

    bool over_left = inside(s.left, p.x, p.y), over_right = inside(s.right, p.x, p.y), over_bar = inside(s.bar, p.x, p.y);
    bool over_ui = over_left || over_right || over_bar || s.menu != Ui::Menu::none;
    bool click = p.pressed && s.drag == Drag::none;

    s.hovered.clear();
    int hovered_index = -1;
    if (!over_ui && s.drag == Drag::none) {
        hovered_index = hit(boxes, p.x, p.y);
        if (hovered_index >= 0)
            s.hovered = placed[size_t(hovered_index)]->comp;
    }
    if (over_left && s.drag == Drag::none)
        for (const Hit &h : s.prev)
            if (h.name.compare(0, 5, "list.") == 0 && inside(h.r, p.x, p.y))
                s.hovered = h.name.substr(5);

    if (click && !over_ui) {
        int sel_index = -1;
        for (size_t i = 0; i < placed.size(); i++)
            if (placed[i]->comp == s.selected)
                sel_index = int(i);
        Handle h = sel_index >= 0 ? handle_at(boxes[size_t(sel_index)], p.x, p.y, 9 * u) : Handle::none;
        bool eye_hit = sel_index >= 0 && h == Handle::none && inside(eye_rect(s, boxes[size_t(sel_index)]), p.x, p.y);
        if (eye_hit) {
            cmd_hide(s.selected, true);
            s.selected.clear();
        } else if (h != Handle::none) {
            s.drag = Drag::scale;
            s.drag_comp = s.selected;
            s.start = placed[size_t(sel_index)]->place;
            s.start_box = boxes[size_t(sel_index)];
            begin_gesture(s);
        } else if (hovered_index >= 0) {
            s.selected = placed[size_t(hovered_index)]->comp;
            s.scroll_to = s.selected;
            s.drag = Drag::move;
            s.drag_comp = s.selected;
            s.start = placed[size_t(hovered_index)]->place;
            s.start_box = boxes[size_t(hovered_index)];
            begin_gesture(s);
        } else {
            s.selected.clear();
        }
        s.sx = p.x;
        s.sy = p.y;
        s.dx = s.dy = 0;
        s.moved = false;
        s.guides.clear();
        if (s.renaming)
            finish_rename(s, true);
    }

    if (s.drag == Drag::move && p.down) {
        float dx = p.x - s.sx, dy = p.y - s.sy;
        if (std::fabs(dx) + std::fabs(dy) > 2 * u)
            s.moved = true;
        if (s.moved) {
            std::vector<Rect> others;
            for (size_t i = 0; i < placed.size(); i++)
                if (placed[i]->comp != s.drag_comp)
                    others.push_back(boxes[i]);
            Snap sn;
            if (!p.alt)
                sn = snap(s.start_box.moved(dx, dy), others, canvas, 8 * u);
            s.dx = dx + sn.dx;
            s.dy = dy + sn.dy;
            s.guides = sn.guides;
            Place q = s.start;
            q.x = s.start.x + canvas.to_ux(s.dx);
            q.y = s.start.y + canvas.to_uy(s.dy);
            cmd_place(s.drag_comp, POS, q);
        }
    } else if (s.drag == Drag::scale && p.down) {
        float k = drag_scale(s.start.scale, s.start_box, s.sx, s.sy, p.x, p.y);
        Place q = s.start;
        q.scale = std::round(k * 100) / 100;
        cmd_place(s.drag_comp, SCALE, q);
    } else if ((s.drag == Drag::opacity || s.drag == Drag::scale_slider) && p.down) {
        const Rect *track = hit_rect(s, s.drag == Drag::opacity ? "slider.opacity" : "slider.scale");
        const Item *sel = item(s.m, s.selected);
        if (sel) {
            Rect tr = track ? *track : Rect{};
            Place q = sel->place;
            if (track && s.drag == Drag::opacity) {
                q.opacity = std::round(slider_value(tr, p.x, 0, 1) * 100) / 100;
                cmd_place(sel->comp, OPACITY, q);
            } else if (track) {
                q.scale = std::round(slider_value(tr, p.x, 0.5f, 2) * 100) / 100;
                cmd_place(sel->comp, SCALE, q);
            }
        }
    }

    bool removing = s.drag == Drag::move && s.moved && s.left_open && inside(s.left, p.x, p.y);

    if (s.drag != Drag::none && (p.released || !p.down)) {
        if (s.drag == Drag::move && s.moved) {
            if (removing) {
                Place q = s.start;
                q.enabled = false;
                cmd_place(s.drag_comp, POS | SHOWN, q);
                s.selected.clear();
            } else {
                s.settle_comp = s.drag_comp;
                s.settle_box = s.start_box.moved(s.dx, s.dy);
                s.settle_until = now + SETTLE_MS;
            }
        } else if (s.drag == Drag::toolbox) {
            bool over_panels = inside(s.left, p.x, p.y) || inside(s.right, p.x, p.y) || inside(s.bar, p.x, p.y);
            if (!over_panels && p.x >= 0) {
                Cmd c;
                c.op = Op::show_at;
                c.comp = s.drag_comp;
                c.x = p.x / canvas.px_per_ux() - UNITS_W / 2;
                c.y = UNITS_H / 2 - p.y / canvas.px_per_uy();
                env.push(c);
                s.selected = s.drag_comp;
            }
        }
        s.drag = Drag::none;
        s.guides.clear();
        end_gesture(s);
    }

    if (!over_ui && s.drag == Drag::none && p.wheel != 0 && !s.selected.empty()) {
        const Item *sel = item(s.m, s.selected);
        if (sel) {
            Place q = sel->place;
            if (p.shift) {
                q.opacity = std::clamp(std::round((q.opacity + p.wheel * STEP_OPACITY) * 100) / 100, 0.0f, 1.0f);
                cmd_place(sel->comp, OPACITY, q);
            } else {
                q.scale = std::clamp(std::round((q.scale + p.wheel * STEP_SCALE) * 100) / 100, 0.5f, 2.0f);
                cmd_place(sel->comp, SCALE, q);
            }
        }
    }

    if (!s.renaming && hud::input::bit(in.keys_pressed, K_DELETE) && !s.selected.empty()) {
        const Item *sel = item(s.m, s.selected);
        if (sel) {
            Place q = sel->place;
            q.enabled = false;
            cmd_place(sel->comp, SHOWN, q);
            s.selected.clear();
        }
    }

    for (size_t i = 0; i < placed.size(); i++) {
        const Item &it = *placed[i];
        bool sel = it.comp == s.selected;
        draw_selection(f, s, p, boxes[i], it, sel, it.comp == s.hovered);
        add_hit(s, "element." + it.comp, boxes[i]);
    }
    for (const Guide &g : s.guides) {
        if (g.vertical)
            dl::line(f, g.at, 0, g.at, s.H, 1.5f * u, GUIDE);
        else
            dl::line(f, 0, g.at, s.W, g.at, 1.5f * u, GUIDE);
    }

    float panel_alpha = s.drag == Drag::move && s.moved && !removing ? 0.35f : 1.0f;
    dl::push_opacity(f, panel_alpha);
    draw_toolbox(f, s, p, click && over_left, removing);
    draw_layers(f, s, p, click && (over_right || s.menu != Ui::Menu::none));
    draw_tabs(f, s, p, click && over_bar);
    dl::pop_opacity(f);

    if (s.drag == Drag::toolbox && p.x >= 0) {
        const Item *it = item(s.m, s.drag_comp);
        if (it) {
            bool over_panels = inside(s.left, p.x, p.y) || inside(s.right, p.x, p.y) || inside(s.bar, p.x, p.y);
            dl::TextStyle st = style(15 * u, TEXT, true, 0.06f);
            std::string t = upper(it->label);
            std::string hint = over_panels ? "RELEASE TO CANCEL" : "RELEASE TO PLACE";
            dl::TextStyle sh = style(11 * u, over_panels ? MUTED : 0xffffffd0u, true, 0.1f);
            float w = std::max(width_of(st, t), width_of(sh, hint)) + 28 * u;
            Rect g = rect_xywh(p.x + 14 * u, p.y + 10 * u, w, 48 * u);
            dl::rect_rounded(f, g.x0 + 2 * u, g.y0 + 4 * u, g.w(), g.h(), 4 * u, SHADOW);
            dl::rect_rounded(f, g.x0, g.y0, g.w(), g.h(), 4 * u, over_panels ? PANEL_HEAD : RED);
            dl::text(f, g.x0 + 14 * u, g.y0 + 7 * u, st, t);
            dl::text(f, g.x0 + 14 * u, g.y0 + 28 * u, sh, hint);
            if (!over_panels) {
                dl::line(f, p.x - 14 * u, p.y, p.x + 14 * u, p.y, 1.5f * u, TEXT);
                dl::line(f, p.x, p.y - 14 * u, p.x, p.y + 14 * u, 1.5f * u, TEXT);
            }
        }
    }
    draw_note(f, s, now);
    add_hit(s, "canvas", Rect{0, 0, s.W, s.H});
    if (s.renaming)
        env.focus(true);
}

}
