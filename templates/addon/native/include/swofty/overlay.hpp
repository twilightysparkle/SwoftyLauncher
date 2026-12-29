// SPDX-License-Identifier: MIT
#pragma once
#include <windows.h>

#include <atomic>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <string>
#include <string_view>
#include <swofty/mixin.hpp>
#include <swofty/overlay_path.hpp>

// Immediate-mode 2D overlay drawn on top of the game. Register a paint callback; the core
// invokes it once per presented frame, on the render thread, with a per-frame Paint handle.
// Issue draw calls through that handle. Coordinates are framebuffer pixels with the origin at
// the top-left; query the drawable size each frame. Colours are 0xRRGGBBAA. Load textures from
// the addon folder once (outside paint) and draw them by id.
//
// v2 calls (rounded rects, gradients, circles, arcs, polylines, styled text, image UVs and
// nine-slice, clip/transform/opacity stacks, safe area, UI scale) need a core that exports
// SwoftyCoreOverlayVersion; v2() says whether it does. On an older core the shape calls fall back
// to the nearest v1 call and the rest draw nothing. v3 calls (input, focus) need version 3; v3()
// says whether the core has them. load_image_rgba needs version 4; v4() says whether the core has it. v5 calls
// (load_font, load_font_memory, TextStyle::font, polygon_concave) need version 5; v5() says whether the core has them.
// From version 6 the core fills the game controller fields of Input (joy_*) and gives mouse buttons to every addon
// while nobody holds focus; v6() says whether it does. hold_pads needs version 7; v7() says whether the core has it.
// The sequence calls (open_sequence, play_sequence, sequence_state, close_sequence) need version 8; v8() says whether
// the core has them.

namespace swofty::overlay {

enum class Result { ok, late, unavailable, invalid };

using Paint = SwoftyPaint;

namespace detail {

inline const SwoftyOverlay *table()
{
    return api && api->version >= 5 ? api->overlay : nullptr;
}

inline uint32_t core_version()
{
    static std::atomic<int> found{-1};
    int f = found.load();
    if (f < 0) {
        using VersionFn = uint32_t (*)(void);
        HMODULE core = GetModuleHandleW(L"swofty_core.dll");
        auto fn = core ? reinterpret_cast<VersionFn>(GetProcAddress(core, "SwoftyCoreOverlayVersion")) : nullptr;
        f = fn ? int(fn()) : 1;
        found = f;
    }
    return uint32_t(f);
}

inline const SwoftyOverlay *table2()
{
    auto t = table();
    return t && core_version() >= 2 ? t : nullptr;
}

inline const SwoftyOverlay *table3()
{
    auto t = table();
    return t && core_version() >= 3 ? t : nullptr;
}

inline const SwoftyOverlay *table4()
{
    auto t = table();
    return t && core_version() >= 4 ? t : nullptr;
}

inline const SwoftyOverlay *table5()
{
    auto t = table();
    return t && core_version() >= 5 ? t : nullptr;
}

inline const SwoftyOverlay *table6()
{
    auto t = table();
    return t && core_version() >= 6 ? t : nullptr;
}

inline const SwoftyOverlay *table7()
{
    auto t = table();
    return t && core_version() >= 7 ? t : nullptr;
}

inline const SwoftyOverlay *table8()
{
    auto t = table();
    return t && core_version() >= 8 ? t : nullptr;
}

// A NUL-terminated copy of s in a per-thread buffer reused across calls; slot picks one of two buffers
// for calls that pass two strings.
inline const char *cstr(std::string_view s, int slot = 0)
{
    static thread_local std::string buf[2];
    return buf[slot & 1].assign(s).c_str();
}

inline Result result(int r)
{
    return r == SWOFTY_ASSET_OK ? Result::ok
           : r == SWOFTY_ASSET_LATE ? Result::late
           : r == SWOFTY_ASSET_UNAVAILABLE ? Result::unavailable
                                           : Result::invalid;
}

}

// The overlay library is usable (feature on and implemented by this core).
inline bool available()
{
    auto t = detail::table();
    return t && t->available();
}

// The core implements the v2 calls.
inline bool v2()
{
    return detail::table2() != nullptr;
}

// The core implements the v3 calls (input and focus).
inline bool v3()
{
    return detail::table3() != nullptr;
}

// The core implements load_image_rgba.
inline bool v4()
{
    return detail::table4() != nullptr;
}

// The core implements loaded fonts and polygon_concave.
inline bool v5()
{
    return detail::table5() != nullptr;
}

// The core fills Input's game controller fields and gives mouse buttons to every addon while nobody holds focus.
inline bool v6()
{
    return detail::table6() != nullptr;
}

// The core implements hold_pads.
inline bool v7()
{
    return detail::table7() != nullptr;
}

// The core implements the sequence calls.
inline bool v8()
{
    return detail::table8() != nullptr;
}

// Register a per-frame paint callback. The token identifies it for remove; pass nullptr to
// ignore it.
inline Result on_paint(SwoftyPaintFn fn, void *user = nullptr, uint32_t *token = nullptr)
{
    auto t = detail::table();
    if (!t)
        return Result::unavailable;
    return detail::result(t->on_paint(fn, user, token));
}

// Drop a paint callback by its token.
inline Result remove(uint32_t token)
{
    auto t = detail::table();
    if (!t)
        return Result::unavailable;
    return detail::result(t->remove(token));
}

// Current drawable size in pixels.
inline void size(const Paint *paint, float *width, float *height)
{
    if (auto t = detail::table())
        t->size(paint, width, height);
}

// Filled rectangle.
inline void rect(Paint *paint, float x, float y, float w, float h, uint32_t rgba)
{
    if (auto t = detail::table())
        t->rect(paint, x, y, w, h, rgba);
}

// Rectangle outline of the given stroke thickness.
inline void rect_outline(Paint *paint, float x, float y, float w, float h, float thickness, uint32_t rgba)
{
    if (auto t = detail::table())
        t->rect_outline(paint, x, y, w, h, thickness, rgba);
}

// Line segment of the given stroke thickness.
inline void line(Paint *paint, float x0, float y0, float x1, float y1, float thickness, uint32_t rgba)
{
    if (auto t = detail::table())
        t->line(paint, x0, y0, x1, y1, thickness, rgba);
}

// Text in the built-in font at the given pixel size; the top-left of the text is (x, y).
inline void text(Paint *paint, float x, float y, float font_size, uint32_t rgba, std::string_view utf8)
{
    if (auto t = detail::table())
        t->text(paint, x, y, font_size, rgba, detail::cstr(utf8));
}

// Bounds the text would occupy at the given pixel size.
inline void measure(const Paint *paint, float font_size, std::string_view utf8, float *width, float *height)
{
    if (auto t = detail::table())
        t->measure(paint, font_size, detail::cstr(utf8), width, height);
}

// Load a texture from a file in the addon folder and register it under an id. Call outside
// paint; the id is then available to image() for the lifetime of the process.
inline Result load_image(std::string_view id, std::string_view file)
{
    auto t = detail::table();
    if (!t)
        return Result::unavailable;
    return detail::result(t->load_image(detail::cstr(id), detail::cstr(file, 1)));
}

// Load a texture from straight RGBA8 pixels in memory, top row first, width*height*4 bytes; the core copies them.
// Loading an id again replaces its pixels. unavailable on a core before overlay version 4.
inline Result load_image_rgba(std::string_view id, uint32_t width, uint32_t height, const void *rgba)
{
    auto t = detail::table4();
    if (!t)
        return Result::unavailable;
    return detail::result(t->load_image_rgba(detail::cstr(id), width, height, rgba));
}

// Draw a loaded texture into the rectangle, multiplied by the tint colour (0xffffffff for none).
inline Result image(Paint *paint, std::string_view id, float x, float y, float w, float h, uint32_t tint = 0xffffffff)
{
    auto t = detail::table();
    if (!t)
        return Result::unavailable;
    return detail::result(t->image(paint, detail::cstr(id), x, y, w, h, tint));
}

inline const char *name(Result r)
{
    return r == Result::ok ? "ok" : r == Result::late ? "late" : r == Result::unavailable ? "unavailable" : "invalid";
}

// ----- v2 -----------------------------------------------------------------------------------------

namespace align {
constexpr uint32_t left = SWOFTY_TEXT_LEFT, center = SWOFTY_TEXT_CENTER, right = SWOFTY_TEXT_RIGHT;
constexpr uint32_t top = SWOFTY_TEXT_TOP, middle = SWOFTY_TEXT_MIDDLE, baseline = SWOFTY_TEXT_BASELINE,
                   bottom = SWOFTY_TEXT_BOTTOM;
}

// How text() lays out and draws a string. size is the font size in pixels: a line box that tall.
// align combines one horizontal and one vertical align:: value and places the text relative to (x, y).
// tracking adds pixels after each glyph; line_height is the line advance as a multiple of size;
// max_width wraps at spaces (0: no wrapping). An outline and a drop shadow draw when their colour's
// alpha is non-zero. font names a font loaded with load_font or load_font_memory (v5); empty is the built-in font.
struct TextStyle {
    float size = 16;
    uint32_t rgba = 0xffffffff;
    uint32_t align = align::left | align::top;
    float tracking = 0;
    float line_height = 1.2f;
    uint32_t outline = 0;
    float outline_px = 0;
    uint32_t shadow = 0;
    float shadow_dx = 0, shadow_dy = 0, shadow_blur = 0;
    float max_width = 0;
    std::string_view font;
};

struct Rect {
    float x = 0, y = 0, w = 0, h = 0;
};

namespace detail {

inline SwoftyTextStyle style(const TextStyle &s)
{
    SwoftyTextStyle c{};
    c.size = sizeof c;
    c.align = s.align;
    c.px = s.size;
    c.rgba = s.rgba;
    c.tracking = s.tracking;
    c.line_height = s.line_height;
    c.outline_rgba = s.outline;
    c.outline_px = s.outline_px;
    c.shadow_rgba = s.shadow;
    c.shadow_dx = s.shadow_dx;
    c.shadow_dy = s.shadow_dy;
    c.shadow_blur = s.shadow_blur;
    c.max_width = s.max_width;
    c.font_id = s.font.empty() ? nullptr : cstr(s.font, 1);
    return c;
}

}

// Filled rectangle with corners of the given radius, anti-aliased.
inline void rect_rounded(Paint *paint, float x, float y, float w, float h, float radius, uint32_t rgba)
{
    if (auto t = detail::table2())
        t->rect_rounded(paint, x, y, w, h, radius, rgba);
    else
        rect(paint, x, y, w, h, rgba);
}

// Outline of a rounded rectangle, drawn inside its bounds.
inline void rect_rounded_outline(Paint *paint, float x, float y, float w, float h, float radius, float thickness,
                                 uint32_t rgba)
{
    if (auto t = detail::table2())
        t->rect_rounded_outline(paint, x, y, w, h, radius, thickness, rgba);
    else
        rect_outline(paint, x, y, w, h, thickness, rgba);
}

// Rectangle (rounded when radius > 0) filled with a linear gradient from one colour to another, top to
// bottom, or left to right when horizontal.
inline void gradient(Paint *paint, float x, float y, float w, float h, uint32_t from, uint32_t to,
                     bool horizontal = false, float radius = 0)
{
    if (auto t = detail::table2())
        t->rect_gradient(paint, x, y, w, h, radius, from, to,
                         horizontal ? SWOFTY_GRADIENT_HORIZONTAL : SWOFTY_GRADIENT_VERTICAL);
    else
        rect(paint, x, y, w, h, from);
}

inline void circle(Paint *paint, float cx, float cy, float radius, uint32_t rgba)
{
    if (auto t = detail::table2())
        t->circle(paint, cx, cy, radius, rgba);
}

// Circle outline, drawn inside the radius.
inline void circle_outline(Paint *paint, float cx, float cy, float radius, float thickness, uint32_t rgba)
{
    if (auto t = detail::table2())
        t->circle_outline(paint, cx, cy, radius, thickness, rgba);
}

// Arc stroke centred on the radius, from angle `from` to `to` in radians: 0 points right and angles grow
// clockwise on screen. A sweep of 2*pi or more is a closed ring.
inline void arc(Paint *paint, float cx, float cy, float radius, float from, float to, float thickness, uint32_t rgba)
{
    if (auto t = detail::table2())
        t->arc(paint, cx, cy, radius, from, to, thickness, rgba);
}

// Connected line strip through count points (xy holds x0, y0, x1, y1, ...), with mitred joins.
inline void polyline(Paint *paint, const float *xy, uint32_t count, float thickness, uint32_t rgba, bool closed = false)
{
    if (auto t = detail::table2()) {
        t->polyline(paint, xy, count, thickness, rgba, closed ? SWOFTY_POLYLINE_CLOSED : 0);
        return;
    }
    for (uint32_t i = 0; xy && i + 1 < count; i++)
        line(paint, xy[2 * i], xy[2 * i + 1], xy[2 * i + 2], xy[2 * i + 3], thickness, rgba);
}

// Filled convex polygon through count points.
inline void polygon(Paint *paint, const float *xy, uint32_t count, uint32_t rgba)
{
    if (auto t = detail::table2())
        t->polygon(paint, xy, count, rgba);
}

// Styled text anchored at (x, y) by style.align.
inline void text(Paint *paint, float x, float y, const TextStyle &style, std::string_view utf8)
{
    if (auto t = detail::table2()) {
        SwoftyTextStyle s = detail::style(style);
        t->text_styled(paint, x, y, &s, detail::cstr(utf8));
        return;
    }
    float w = 0, h = 0;
    measure(paint, style.size, utf8, &w, &h);
    uint32_t ha = style.align & 0x0f, va = style.align & 0xf0;
    x -= ha == align::center ? w / 2 : ha == align::right ? w : 0;
    y -= va == align::middle ? h / 2 : va == align::bottom ? h : va == align::baseline ? h * 0.75f : 0;
    text(paint, x, y, style.size, style.rgba, utf8);
}

// Bounds styled text would occupy: the widest line and the height of all lines.
inline void measure(const Paint *paint, const TextStyle &style, std::string_view utf8, float *width, float *height)
{
    if (auto t = detail::table2()) {
        SwoftyTextStyle s = detail::style(style);
        t->measure_styled(paint, &s, detail::cstr(utf8), width, height);
        return;
    }
    measure(paint, style.size, utf8, width, height);
}

// Styled text aligned inside a rectangle by style.align (left/center/right, top/middle/bottom).
inline void text_in(Paint *paint, const Rect &r, const TextStyle &style, std::string_view utf8)
{
    uint32_t ha = style.align & 0x0f, va = style.align & 0xf0;
    float x = ha == align::center ? r.x + r.w / 2 : ha == align::right ? r.x + r.w : r.x;
    float y = va == align::middle ? r.y + r.h / 2 : va == align::bottom ? r.y + r.h : r.y;
    TextStyle s = style;
    if (va == align::baseline)
        s.align = ha | align::middle;
    text(paint, x, y, s, utf8);
}

// Draw the part (u0, v0)-(u1, v1) of a loaded texture, in 0..1 texture coordinates, into the rectangle.
inline Result image(Paint *paint, std::string_view id, float x, float y, float w, float h, float u0, float v0, float u1,
                    float v1, uint32_t tint = 0xffffffff)
{
    auto t = detail::table2();
    if (!t)
        return Result::unavailable;
    return detail::result(t->image_uv(paint, detail::cstr(id), x, y, w, h, u0, v0, u1, v1, tint));
}

// Nine-slice panel: the corners of a loaded texture (left/top/right/bottom insets in texture pixels)
// keep their size times scale, the edges stretch along one axis and the centre along both.
inline Result image_nine(Paint *paint, std::string_view id, float x, float y, float w, float h, float left, float top,
                         float right, float bottom, float scale = 1, uint32_t tint = 0xffffffff)
{
    auto t = detail::table2();
    if (!t)
        return Result::unavailable;
    return detail::result(
        t->image_nine(paint, detail::cstr(id), x, y, w, h, left, top, right, bottom, scale, tint));
}

// Pixel size of a loaded texture.
inline Result image_size(std::string_view id, float *width, float *height)
{
    auto t = detail::table2();
    if (!t)
        return Result::unavailable;
    return detail::result(t->image_size(detail::cstr(id), width, height));
}

// Clip later drawing to a rectangle (intersected with the current clip; under a transform, the
// rectangle's screen bounds). Pair every push with a pop inside the same paint callback.
inline void push_clip(Paint *paint, float x, float y, float w, float h)
{
    if (auto t = detail::table2())
        t->push_clip(paint, x, y, w, h);
}

inline void pop_clip(Paint *paint)
{
    if (auto t = detail::table2())
        t->pop_clip(paint);
}

// Multiply the current transform by m = {a, b, c, d, e, f}: x' = a*x + c*y + e, y' = b*x + d*y + f.
inline void push_transform(Paint *paint, const float m[6])
{
    if (auto t = detail::table2())
        t->push_transform(paint, m);
}

inline void pop_transform(Paint *paint)
{
    if (auto t = detail::table2())
        t->pop_transform(paint);
}

inline void push_translate(Paint *paint, float dx, float dy)
{
    const float m[6] = {1, 0, 0, 1, dx, dy};
    push_transform(paint, m);
}

inline void push_scale(Paint *paint, float sx, float sy, float cx = 0, float cy = 0)
{
    const float m[6] = {sx, 0, 0, sy, cx - sx * cx, cy - sy * cy};
    push_transform(paint, m);
}

// Rotate by angle radians (clockwise on screen) about (cx, cy).
inline void push_rotate(Paint *paint, float angle, float cx = 0, float cy = 0)
{
    float c = std::cos(angle), s = std::sin(angle);
    const float m[6] = {c, s, -s, c, cx - c * cx + s * cy, cy - s * cx - c * cy};
    push_transform(paint, m);
}

// Multiply the alpha of later drawing by opacity (0..1).
inline void push_opacity(Paint *paint, float opacity)
{
    if (auto t = detail::table2())
        t->push_opacity(paint, opacity);
}

inline void pop_opacity(Paint *paint)
{
    if (auto t = detail::table2())
        t->pop_opacity(paint);
}

// The part of the frame a HUD should stay inside: the frame inset by 3.5% on each side.
inline Rect safe_area(const Paint *paint)
{
    Rect r;
    if (auto t = detail::table2()) {
        t->safe_area(paint, &r.x, &r.y, &r.w, &r.h);
    } else {
        size(paint, &r.w, &r.h);
        r.x = std::round(r.w * 0.035f);
        r.y = std::round(r.h * 0.035f);
        r.w -= 2 * r.x;
        r.h -= 2 * r.y;
    }
    return r;
}

// Scale from a 1920x1080 layout to this frame: min(width / 1920, height / 1080).
inline float ui_scale(const Paint *paint)
{
    if (auto t = detail::table2())
        return t->ui_scale(paint);
    float w = 0, h = 0;
    size(paint, &w, &h);
    return w > 0 && h > 0 ? (w / 1920 < h / 1080 ? w / 1920 : h / 1080) : 1;
}

// Scoped pushes: each pops what it pushed when it goes out of scope.
struct ClipScope {
    Paint *paint;
    ClipScope(Paint *p, float x, float y, float w, float h) : paint(p) { push_clip(p, x, y, w, h); }
    ~ClipScope() { pop_clip(paint); }
    ClipScope(const ClipScope &) = delete;
    ClipScope &operator=(const ClipScope &) = delete;
};

struct TransformScope {
    Paint *paint;
    TransformScope(Paint *p, const float m[6]) : paint(p) { push_transform(p, m); }
    ~TransformScope() { pop_transform(paint); }
    TransformScope(const TransformScope &) = delete;
    TransformScope &operator=(const TransformScope &) = delete;
};

struct OpacityScope {
    Paint *paint;
    OpacityScope(Paint *p, float opacity) : paint(p) { push_opacity(p, opacity); }
    ~OpacityScope() { pop_opacity(paint); }
    OpacityScope(const OpacityScope &) = delete;
    OpacityScope &operator=(const OpacityScope &) = delete;
};

// ----- v3: input ----------------------------------------------------------------------------------

namespace mouse {
constexpr uint32_t left = SWOFTY_MOUSE_LEFT, right = SWOFTY_MOUSE_RIGHT, middle = SWOFTY_MOUSE_MIDDLE;
}

namespace pad {
constexpr uint32_t up = SWOFTY_PAD_UP, down = SWOFTY_PAD_DOWN, left = SWOFTY_PAD_LEFT, right = SWOFTY_PAD_RIGHT;
constexpr uint32_t a = SWOFTY_PAD_A, b = SWOFTY_PAD_B, x = SWOFTY_PAD_X, y = SWOFTY_PAD_Y;
constexpr uint32_t lb = SWOFTY_PAD_LB, rb = SWOFTY_PAD_RB, start = SWOFTY_PAD_START, back = SWOFTY_PAD_BACK;
}

// This frame's input for the calling addon. While nobody holds focus every addon gets the cursor
// position, key states, gamepad and game controller state (for hotkeys) and, from overlay version 6, the
// mouse buttons; the addon holding focus also gets the wheel and typed text; while another addon holds
// focus, x and y are -1 and nothing else is set. Positions are framebuffer pixels. keys_pressed holds keys
// that went down this frame, keys_typed also their auto-repeats. pad_pressed holds gamepad buttons that
// went down this frame; a held d-pad direction (or the left stick past half way) presses again after
// 400 ms, then every 90 ms. joy_pressed holds the wheel and joystick buttons (0-31) that went down since
// the last frame, from the game's own DirectInput reads (overlay version 6).
struct Input : SwoftyInput {
    Input()
        : SwoftyInput{}
    {
        size = sizeof(SwoftyInput);
        x = y = -1;
    }

    bool key_down(uint32_t vk) const { return vk < 256 && (keys_down[vk >> 3] >> (vk & 7) & 1); }

    bool key_pressed(uint32_t vk) const { return vk < 256 && (keys_pressed[vk >> 3] >> (vk & 7) & 1); }

    bool key_typed(uint32_t vk) const { return vk < 256 && (keys_typed[vk >> 3] >> (vk & 7) & 1); }

    bool pad_held(uint32_t button) const { return (pad_buttons & button) != 0; }

    bool pad_hit(uint32_t button) const { return (pad_pressed & button) != 0; }

    bool joy_held(uint32_t button) const { return button < 32 && (joy_buttons >> button & 1); }

    bool joy_hit(uint32_t button) const { return button < 32 && (joy_pressed >> button & 1); }

    // A key, mouse button, gamepad button or game controller button went down this frame.
    bool any_pressed() const
    {
        if (pressed || pad_pressed || joy_pressed)
            return true;
        for (uint8_t b : keys_pressed)
            if (b)
                return true;
        return false;
    }

    bool clicked(uint32_t button = mouse::left) const { return (pressed & button) != 0; }

    bool held(uint32_t button = mouse::left) const { return (buttons & button) != 0; }

    bool inside(float rx, float ry, float rw, float rh) const
    {
        return x >= rx && y >= ry && x < rx + rw && y < ry + rh;
    }
};

inline Input input(const Paint *paint)
{
    Input in;
    if (auto t = detail::table3())
        t->input(paint, &in);
    return in;
}

// Take (true) or give back (false) input focus for the calling addon. While an addon holds it the
// core keeps mouse buttons, the wheel, typed text and key presses from the game and draws a cursor;
// the focus goes back by itself when the addon stops painting for 2 s. late: the focus is taken but
// the core has not hooked the game window yet.
inline Result focus(bool on)
{
    auto t = detail::table3();
    if (!t)
        return Result::unavailable;
    return detail::result(t->focus(on ? 1 : 0));
}

// Ask (true) for the game to read controllers as untouched while the calling addon holds focus: call it after
// focus(true). The request ends with the focus. A button, trigger or stick held when the focus ends stays kept until
// released, for 2.5 s at most. Nothing is kept while the car can be driven (a session that is not paused), or once the
// addon has not read input() for 2 s. Without this call controllers reach the game. invalid: the addon does not hold
// focus; unavailable on a core before overlay version 7.
inline Result hold_pads(bool on)
{
    auto t = detail::table7();
    if (!t)
        return Result::unavailable;
    return detail::result(t->hold_pads(on ? 1 : 0));
}

// ----- v8: videos ---------------------------------------------------------------------------------

// Open a .swseq pack (1920x1080 baseline JPEG frames at 50 fps) under an image id: image() draws it. file is relative
// to the addon's folder, or an absolute path ending in .swseq. It reads the pack's index at once, so call it where
// load_image() would go, not in a paint callback. It draws nothing before its first frame, and nothing
// unless the game has shown a menu, a cutscene or a replay for a quarter of a second: not in photo mode, and not on
// a session's pause menu. At most two are open;
// closing one makes room at once.
// unavailable while SWOFTY_OVERLAY_KILL switches sequences off, or before overlay version 8.
inline Result open_sequence(std::string_view id, std::string_view file)
{
    auto t = detail::table8();
    if (!t)
        return Result::unavailable;
    return detail::result(t->open_sequence(detail::cstr(id), detail::cstr(file, 1)));
}

// Start the sequence's clock at the next frame drawn. It ends on time; frames not decoded in time are skipped.
inline Result play_sequence(std::string_view id)
{
    auto t = detail::table8();
    if (!t)
        return Result::unavailable;
    return detail::result(t->play_sequence(detail::cstr(id)));
}

// The sequence's state; out.state is SWOFTY_SEQUENCE_*.
inline Result sequence_state(std::string_view id, SwoftySequenceState &out)
{
    auto t = detail::table8();
    out = {};
    out.size = sizeof out;
    if (!t)
        return Result::unavailable;
    return detail::result(t->sequence_state(detail::cstr(id), &out));
}

// Free the sequence. It also closes when the addon has no paint callback left.
inline Result close_sequence(std::string_view id)
{
    auto t = detail::table8();
    if (!t)
        return Result::unavailable;
    return detail::result(t->close_sequence(detail::cstr(id)));
}

// ----- v5: fonts and concave fills ---------------------------------------------------------------

// Load a TrueType or OpenType font (TrueType or CFF outlines) from a file in the addon folder under an id; TextStyle::font
// names it. Loading an id again replaces it. unavailable on a core before overlay version 5.
inline Result load_font(std::string_view id, std::string_view file)
{
    auto t = detail::table5();
    if (!t)
        return Result::unavailable;
    return detail::result(t->load_font(detail::cstr(id), detail::cstr(file, 1)));
}

// Load a font from bytes in memory; the core copies them.
inline Result load_font_memory(std::string_view id, const void *bytes, size_t size)
{
    auto t = detail::table5();
    if (!t)
        return Result::unavailable;
    if (size > UINT32_MAX)
        return Result::invalid;
    return detail::result(t->load_font_memory(detail::cstr(id), bytes, uint32_t(size)));
}

// Filled simple polygon through count points, convex or concave, either winding, with an anti-aliased edge. Draws
// nothing on a core before overlay version 5.
inline void polygon_concave(Paint *paint, const float *xy, uint32_t count, uint32_t rgba)
{
    if (auto t = detail::table5())
        t->polygon_concave(paint, xy, count, rgba);
}

}
