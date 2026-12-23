#pragma once

#include <cstdio>

#include "core/frontend/setting_graph.hpp"
#include "core/hud/drawlist/primitives.hpp"
#include "core/hud/drawlist/shapes.hpp"
#include "core/hud/drawlist/state.hpp"
#include "core/hud/drawlist/text.hpp"

namespace frontend::graphs {

// Match the description column of options_edit_screen. F1 centres the 1920 x 1080 safe canvas on wide displays.
struct Panel {
    float x, y, scale;
    static constexpr float width = 572, height = 326;
};

inline Panel panel(const hud::drawlist::Frame &frame)
{
    float scale = hud::drawlist::ui_scale(frame);
    return {frame.width * .5f + 306 * scale, frame.height * .5f + 84 * scale, scale};
}

// Keep the headline and tick labels identical at half-tenths, e.g. 31.25%.
inline int percent_tenths(float value) { return int(std::round(value * 1000)); }

inline void draw(hud::drawlist::Frame &frame, const Series &s)
{
    namespace dl = hud::drawlist;
    if (s.count < 2 || s.count > s.samples.size() || frame.width <= 0 || frame.height <= 0)
        return;
    auto box = panel(frame);
    const float transform[]{box.scale, 0, 0, box.scale, box.x, box.y};
    dl::push_transform(frame, transform);
    dl::push_clip(frame, 0, 0, box.width, box.height);
    constexpr float left = 78, right = 518, top = 66, bottom = 226;
    constexpr uint32_t white = 0xffffffff, grey = 0xd9d9dfff, grid = 0xffffff36;
    const auto accent = s.graph.colour;
    auto text = [&](float x, float y, float px, uint32_t colour, std::string_view value, float align = 0, float max = 500) {
        float width = 0;
        dl::measure(px, value, &width, nullptr);
        if (width > max) {
            px *= max / width;
            width = max;
        }
        dl::text(frame, x - align * width, y, px, colour, value);
    };
    dl::rect(frame, 0, 0, box.width, box.height, 0x202126ee);
    dl::rect_outline(frame, 0, 0, box.width, box.height, 1, 0xffffff38);
    text(18, 12, 24, white, s.graph.label, 0, 355);
    dl::rect(frame, 18, 48, 536, 1, grid);
    bool instant = s.graph.milliseconds && s.span == 0;
    char buf[40];
    if (instant)
        text(554, 13, 21, accent, "Instant", 1);
    else {
        std::snprintf(buf, sizeof buf, "%.1f%% at %g%s", percent_tenths(s.at(.5f)) * .1, s.span * .5,
                      s.graph.milliseconds ? " ms" : "%");
        text(554, 13, 21, accent, buf, 1, 175);
    }
    for (int i = 0; i <= 2; ++i) {
        float y = top + (bottom - top) * i * .5f;
        dl::rect(frame, left, y, right - left, 1, grid);
        text(left - 12, y - 10, 19, grey, i == 0 ? "100%" : i == 1 ? "50%" : "0%", 1);
    }
    auto y = [&](float value) { return bottom - (bottom - top) * value; };
    for (int i = 0; i <= 4; ++i) {
        float x = left + (right - left) * i * .25f;
        dl::rect(frame, x, top, 1, bottom - top, grid);
        if (instant && i != 0 && i != 4)
            continue;
        if (instant)
            text(x, 245, 19, grey, i == 0 ? "Press" : "Held", .5f);
        else {
            // A quarter of a millisecond is representable for any allowed integer span.
            std::snprintf(buf, sizeof buf, "%.*f%s",
                          (s.span * i) % 2   ? 2
                          : (s.span * i) % 4 ? 1
                                             : 0,
                          s.span * i * .25, s.graph.milliseconds ? " ms" : "%");
            text(x, 245, 19, grey, buf, .5f, 104);
        }
        float value = s.at(i * .25f);
        int tenths = percent_tenths(value);
        std::snprintf(buf, sizeof buf, "%.*f%%", tenths % 10 ? 1 : 0, tenths * .1);
        text(x, 273, 23, accent, buf, .5f);
        dl::rect(frame, x - 3, y(value) - 3, 7, 7, accent);
    }
    float dx = (right - left) / (s.count - 1);
    std::array<float, SWOFTY_SETTING_GRAPH_POINTS * 2> points{};
    for (uint32_t i = 0; i < s.count; ++i) {
        points[i * 2] = left + dx * i;
        points[i * 2 + 1] = y(s.samples[i]);
    }
    dl::polyline(frame, points.data(), s.count, 3, accent, 0);
    dl::pop_clip(frame);
    dl::pop_transform(frame);
}

inline void paint(hud::drawlist::Frame &frame, uint64_t now)
{
    if (auto s = preview().snapshot(now))
        draw(frame, *s);
}

}
