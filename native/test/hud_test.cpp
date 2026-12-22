// Host-native unit test for the portable overlay draw list (native/src/core/hud/hud_drawlist.hpp). The
// D3D12 present hook and GPU renderer can only run in game; this covers everything that does not: the
// tessellation (golden vertex counts and bounds), batching, the clip/transform/opacity stacks, the font
// metrics and text layout, image decoding, the paint registry and the image registry. With a second
// argument it rasterises a probe scene on the CPU to <dir>/hud-scene.png. Built and run by
// native/test/run_hud_test.sh.

#include "core/hud/hud_drawlist.hpp"
#include "core/hud/hud_font_atlas.hpp"
#include "core/hud/hud_guard.hpp"
#include "core/hud/hud_image.hpp"
#include "core/hud/hud_input.hpp"
#include "core/hud/text_entry.hpp"
#include "core/hud/hud_png.hpp"
#include "core/render/exec_plan.hpp"

#include <array>
#include <cstddef>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

static int failures;

#define CHECK(cond, msg)                                                                                                         \
    do {                                                                                                                         \
        if (cond) {                                                                                                              \
            printf("ok  : %s\n", msg);                                                                                           \
        } else {                                                                                                                 \
            printf("FAIL: %s\n", msg);                                                                                           \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

struct Bounds {
    float x0 = 1e9f, y0 = 1e9f, x1 = -1e9f, y1 = -1e9f;
};

static Bounds bounds(const hud::drawlist::Frame &f, size_t from = 0)
{
    Bounds b;
    for (size_t i = from; i < f.verts.size(); i++) {
        b.x0 = std::min(b.x0, f.verts[i].x), b.y0 = std::min(b.y0, f.verts[i].y);
        b.x1 = std::max(b.x1, f.verts[i].x), b.y1 = std::max(b.y1, f.verts[i].y);
    }
    return b;
}

static bool near(float a, float b, float eps = 1e-3f) { return std::fabs(a - b) <= eps; }

static hud::drawlist::Frame frame(float w = 1920, float h = 1080)
{
    hud::drawlist::Frame f;
    hud::drawlist::begin(f, w, h);
    return f;
}

static void paint_box(SwoftyPaint *paint, void *user)
{
    auto &f = *reinterpret_cast<hud::drawlist::Frame *>(paint);
    int tag = int(reinterpret_cast<intptr_t>(user));
    hud::drawlist::rect(f, 10, 20, 30, 40, 0x112233ff);
    hud::drawlist::text(f, 1, 2, 16, 0xffffffff, tag == 7 ? "seven" : "x");
}

static void paint_leaky(SwoftyPaint *paint, void *)
{
    auto &f = *reinterpret_cast<hud::drawlist::Frame *>(paint);
    hud::drawlist::push_clip(f, 0, 0, 10, 10);
    hud::drawlist::push_opacity(f, 0.5f);
    const float m[6] = {2, 0, 0, 2, 100, 100};
    hud::drawlist::push_transform(f, m);
}

static void paint_after(SwoftyPaint *paint, void *)
{
    hud::drawlist::rect(*reinterpret_cast<hud::drawlist::Frame *>(paint), 50, 60, 10, 10, 0xff0000ff);
}

static void paint_nothing(SwoftyPaint *paint, void *user)
{
    (void)paint;
    (void)user;
}

static void test_font()
{
    using namespace hud::font;
    CHECK(GLYPH_COUNT >= 190 && find('A') && find(0xe9) && find(0x20ac), "the atlas has ASCII, Latin-1 and the euro sign");
    CHECK(glyph(0x4e2d) == find('?'), "a codepoint the font lacks draws as ?");
    CHECK(glyph(0xa0) == find(' ') && glyph('\t') == find(' '), "a no-break space and a tab draw as a space");
    CHECK(kern('A', 'V') < 0 && kern('T', 'a') < 0 && kern('x', 'x') == 0, "kerning pairs come from the font");
    CHECK(BASELINE > 0.6f && BASELINE < 0.9f, "the baseline sits inside the one-em text box");
    const Glyph *a = find('A');
    CHECK(a && near((a->x1 - a->x0) * ATLAS_EM, float(a->u1 - a->u0)) && near((a->y1 - a->y0) * ATLAS_EM, float(a->v1 - a->v0)),
          "a glyph quad and its atlas rect have the same size");
    size_t i = 0;
    CHECK(decode("\xc3", i) == 0xfffd, "a cut-off sequence decodes to U+FFFD");
    i = 0;
    CHECK(decode("\xe2\x82\xac", i) == 0x20ac && i == 3, "a three-byte sequence decodes");
}

static void test_measure()
{
    float w = -1, h = -1;
    hud::drawlist::measure(16, "", &w, &h);
    CHECK(w == 0 && h == 16, "measure of empty text is zero wide and one line tall");
    float a = 0, v = 0, av = 0;
    hud::drawlist::measure(32, "A", &a, nullptr);
    hud::drawlist::measure(32, "V", &v, nullptr);
    hud::drawlist::measure(32, "AV", &av, nullptr);
    CHECK(near(av, a + v + hud::font::kern('A', 'V') * 32), "measure applies kerning between glyphs");
    float w12 = 0, w72 = 0;
    hud::drawlist::measure(12, "Lap 12 / 57", &w12, nullptr);
    hud::drawlist::measure(72, "Lap 12 / 57", &w72, nullptr);
    CHECK(near(w72, w12 * 6, 1e-2f) && w12 > 0, "width scales with the font size");
    hud::drawlist::measure(20, "one\ntwo\nthree", &w, &h);
    float three = 0;
    hud::drawlist::measure(20, "three", &three, nullptr);
    CHECK(near(h, 20 + 2 * 24) && near(w, three), "lines split at newlines: height adds 1.2 em per line, width is the widest");
    hud::drawlist::TextStyle s;
    s.px = 20;
    s.max_width = 60;
    std::vector<hud::drawlist::Line> lines;
    hud::drawlist::layout(s, "box box box box", lines);
    bool fits = true;
    for (auto &l : lines)
        fits = fits && l.width <= 60.001f;
    CHECK(lines.size() >= 2 && fits, "max_width wraps at spaces and every line fits");
    hud::drawlist::layout(s, "WWWWWWWWWWWWWW", lines);
    CHECK(lines.size() >= 2, "a word wider than max_width breaks mid-word");
    s.tracking = 2;
    s.max_width = 0;
    float tw = 0;
    hud::drawlist::measure(s, "abc", &tw, nullptr);
    float plain = 0;
    hud::drawlist::measure(20, "abc", &plain, nullptr);
    CHECK(near(tw, plain + 4), "tracking adds pixels between glyphs");
}

static void test_culling()
{
    hud::drawlist::Frame f = frame();
    hud::drawlist::rect(f, 0, 0, 0, 10, 0xff0000ff);
    CHECK(f.verts.empty(), "zero-width rect is dropped");
    hud::drawlist::rect(f, 0, 0, 10, 10, 0x00000000);
    CHECK(f.verts.empty(), "fully transparent rect is dropped");
    hud::drawlist::line(f, 5, 5, 5, 5, 1, 0xffffffff);
    CHECK(f.verts.empty(), "zero-length line is dropped");
    hud::drawlist::text(f, 0, 0, 16, 0xffffffff, "");
    CHECK(f.verts.empty(), "empty text is dropped");
    hud::drawlist::text(f, 0, 0, 16, 0xffffffff, "   ");
    CHECK(f.verts.empty(), "spaces draw nothing");
    hud::drawlist::rect_outline(f, 0, 0, 10, 10, 0, 0xffffffff);
    CHECK(f.verts.empty(), "zero-thickness outline is dropped");
    hud::drawlist::circle(f, 5, 5, 0, 0xffffffff);
    hud::drawlist::arc(f, 5, 5, 10, 1, 1, 2, 0xffffffff);
    CHECK(f.verts.empty(), "zero-radius circles and empty arcs are dropped");
    hud::drawlist::push_opacity(f, 0);
    hud::drawlist::rect(f, 0, 0, 10, 10, 0xffffffff);
    hud::drawlist::pop_opacity(f);
    CHECK(f.verts.empty(), "nothing draws at zero opacity");
}

static void test_v1_geometry()
{
    hud::drawlist::Frame f = frame();
    hud::drawlist::rect(f, 10, 20, 30, 40, 0x11223344);
    CHECK(f.verts.size() == 6, "a rect is two triangles");
    Bounds b = bounds(f);
    CHECK(b.x0 == 10 && b.y0 == 20 && b.x1 == 40 && b.y1 == 60, "a rect covers exactly its rectangle (no fringe)");
    CHECK(f.verts[0].rgba == 0x44332211u && f.verts[0].mode == hud::drawlist::SOLID, "colours pack little-endian RGBA");
    size_t at = f.verts.size();
    hud::drawlist::rect_outline(f, 0, 0, 100, 50, 3, 0xffffffff);
    CHECK(f.verts.size() - at == 24, "an outline is four rects");
    Bounds o = bounds(f, at);
    CHECK(o.x0 == 0 && o.y0 == 0 && o.x1 == 100 && o.y1 == 50, "an outline stays inside its rectangle");
    at = f.verts.size();
    hud::drawlist::line(f, 0, 0, 100, 0, 4, 0xffffffff);
    Bounds l = bounds(f, at);
    CHECK(f.verts.size() - at == 6 && l.y0 == -2 && l.y1 == 2 && l.x1 == 100, "a line is a quad of its thickness");
    at = f.verts.size();
    hud::drawlist::text(f, 7, 8, 18, 0xffffffff, "hi");
    CHECK(f.verts.size() - at == 12 && f.verts[at].mode == hud::drawlist::sdf_mode(0, 0), "text is one SDF quad per glyph");
    Bounds t = bounds(f, at);
    CHECK(t.y0 >= 8 - 18 * 0.25f && t.y1 <= 8 + 18 * 1.25f && t.x0 >= 7 - 18 * 0.3f, "text sits around its one-em box");
    at = f.verts.size();
    hud::drawlist::image(f, 3, 100, 100, 64, 64, 0x80808080);
    CHECK(f.verts.size() - at == 6 && f.verts[at].mode == hud::drawlist::IMAGE && f.verts[at].rgba == 0x80808080u,
          "an image is one textured quad with its tint");
    CHECK(f.batches.back().tex == 4, "an image batch binds texture slot + 1");
}

static void test_v2_geometry()
{
    hud::drawlist::Frame f = frame();
    hud::drawlist::rect_rounded(f, 100, 100, 200, 80, 0, 0xffffffff);
    CHECK(f.verts.size() == 30, "a square-cornered AA rect is a 4-point fan plus fringe (9n-6)");
    Bounds b = bounds(f);
    CHECK(near(b.x0, 99.5f) && near(b.y0, 99.5f) && near(b.x1, 300.5f) && near(b.y1, 180.5f),
          "the AA fringe reaches half a pixel outside");
    size_t at = f.verts.size();
    hud::drawlist::rect_rounded(f, 100, 100, 200, 80, 10, 0xffffffff);
    CHECK(f.verts.size() - at == 174, "radius 10 corners take 4 segments each: 20 points, 174 vertices");
    at = f.verts.size();
    hud::drawlist::rect_rounded(f, 0, 0, 20, 20, 100, 0xffffffff);
    Bounds pill = bounds(f, at);
    CHECK(near(pill.x1 - pill.x0, 21, 0.05f) && near(pill.y1 - pill.y0, 21, 0.05f) && f.verts.size() - at == 9 * 16 - 6,
          "a radius larger than half the size makes a circle without doubled points");
    at = f.verts.size();
    hud::drawlist::circle(f, 500, 500, 50, 0xffffffff);
    CHECK(f.verts.size() - at == 282, "a radius 50 circle has 32 points");
    Bounds c = bounds(f, at);
    CHECK(near(c.x0, 449.5f, 0.02f) && near(c.x1, 550.5f, 0.02f), "circle bounds are the radius plus the fringe");
    at = f.verts.size();
    hud::drawlist::circle_outline(f, 500, 500, 50, 4, 0xffffffff);
    CHECK(f.verts.size() - at == 32 * 18, "a circle outline is 18 vertices per segment");
    Bounds co = bounds(f, at);
    CHECK(co.x1 <= 550.5f + 0.02f && co.x1 >= 549.5f, "a circle outline stays inside its radius");
    at = f.verts.size();
    const float pts[] = {0, 0, 100, 0, 100, 100};
    hud::drawlist::polyline(f, pts, 3, 3, 0xffffffff, 0);
    CHECK(f.verts.size() - at == 36, "an open 3-point polyline is two segments of 18 vertices");
    at = f.verts.size();
    hud::drawlist::polyline(f, pts, 3, 0.5f, 0xffffffff, 0);
    CHECK(f.verts.size() - at == 24, "a hairline polyline is 12 vertices per segment");
    CHECK((f.verts[at + 2].rgba >> 24) == 128, "a half-pixel hairline is half opaque");
    at = f.verts.size();
    hud::drawlist::polyline(f, pts, 3, 2, 0xffffffff, SWOFTY_POLYLINE_CLOSED);
    CHECK(f.verts.size() - at == 54, "a closed 3-point polyline has three segments");
    at = f.verts.size();
    hud::drawlist::arc(f, 0, 0, 100, 0, hud::drawlist::PI / 2, 10, 0xffffffff);
    size_t arc_n = f.verts.size() - at;
    Bounds a = bounds(f, at);
    CHECK(arc_n % 18 == 0 && arc_n / 18 >= 8, "a quarter arc is a stroke of several segments");
    CHECK(near(a.x1, 105.5f, 0.05f) && near(a.y1, 105.5f, 0.05f) && a.x0 > -1 && a.y0 > -1,
          "a quarter arc from 0 to pi/2 sweeps clockwise into +x +y, (thickness + 1) / 2 each side of the radius");
    at = f.verts.size();
    hud::drawlist::arc(f, 0, 0, 100, 0, 2 * hud::drawlist::PI, 10, 0xffffffff);
    CHECK((f.verts.size() - at) % 18 == 0, "a full arc is a closed ring");
    at = f.verts.size();
    hud::drawlist::rect_gradient(f, 0, 0, 100, 100, 0, 0xff0000ff, 0x0000ffff, SWOFTY_GRADIENT_VERTICAL);
    CHECK(f.verts.size() - at == 30, "a gradient rect is an AA rect");
    uint32_t top = 0, bottom = 0;
    for (size_t i = at; i < f.verts.size(); i++) {
        if (f.verts[i].y < 50 && (f.verts[i].rgba >> 24) == 255)
            top = f.verts[i].rgba;
        if (f.verts[i].y > 50 && (f.verts[i].rgba >> 24) == 255)
            bottom = f.verts[i].rgba;
    }
    CHECK(top == 0xff0000ffu && bottom == 0xffff0000u, "a vertical gradient runs from the top colour to the bottom one");
    at = f.verts.size();
    const float tri[] = {0, 0, 50, 0, 25, 40};
    hud::drawlist::polygon(f, tri, 3, 0xffffffff);
    CHECK(f.verts.size() - at == 21, "a filled triangle is one fan triangle plus fringe");
    const float ccw[] = {25, 40, 50, 0, 0, 0};
    at = f.verts.size();
    hud::drawlist::polygon(f, ccw, 3, 0xffffffff);
    Bounds pc = bounds(f, at);
    CHECK(near(pc.y0, -0.5f, 0.01f), "the fringe goes outward for either winding");
}

static void test_text_effects()
{
    hud::drawlist::Frame f = frame();
    hud::drawlist::TextStyle s;
    s.px = 24;
    s.outline_rgba = 0x000000ff;
    s.outline_px = 2;
    s.shadow_rgba = 0x00000080;
    s.shadow_dx = 2;
    s.shadow_dy = 2;
    s.shadow_blur = 3;
    hud::drawlist::text(f, 0, 0, s, "Ab");
    CHECK(f.verts.size() == 36, "shadow, outline and fill each draw one quad per glyph");
    CHECK((f.verts[0].mode & 0xff) == hud::drawlist::SDF && (f.verts[0].mode >> 16 & 0xff) == 24, "the shadow pass is blurred");
    CHECK((f.verts[12].mode >> 8 & 0xff) > 0 && (f.verts[24].mode >> 8 & 0xff) == 0, "the outline pass is dilated");
    CHECK(f.batches.size() == 1 && f.batches[0].tex == hud::drawlist::TEX_FONT, "text is one batch on the font atlas");
    hud::drawlist::Frame g = frame();
    hud::drawlist::TextStyle c;
    c.px = 20;
    c.align = SWOFTY_TEXT_CENTER | SWOFTY_TEXT_MIDDLE;
    hud::drawlist::text(g, 960, 540, c, "Centre");
    Bounds b = bounds(g);
    CHECK(std::fabs((b.x0 + b.x1) / 2 - 960) < 3 && std::fabs((b.y0 + b.y1) / 2 - 540) < 6, "centred text centres on its anchor");
    hud::drawlist::Frame r = frame();
    c.align = SWOFTY_TEXT_RIGHT | SWOFTY_TEXT_BASELINE;
    hud::drawlist::text(r, 500, 300, c, "Right");
    float w = 0;
    hud::drawlist::measure(c, "Right", &w, nullptr);
    Bounds rb = bounds(r);
    CHECK(rb.x1 <= 500 + hud::font::SPREAD + 1 && rb.x0 >= 500 - w - hud::font::SPREAD - 1 && rb.y1 > 300 && rb.y0 < 300,
          "right/baseline text ends at x with its baseline on y");
}

static void test_batches()
{
    hud::drawlist::Frame f = frame();
    hud::drawlist::rect(f, 0, 0, 10, 10, 0xffffffff);
    hud::drawlist::text(f, 0, 0, 16, 0xffffffff, "A");
    hud::drawlist::rect(f, 0, 0, 10, 10, 0xffffffff);
    CHECK(f.batches.size() == 1 && f.batches[0].tex == hud::drawlist::TEX_FONT && f.batches[0].count == 18,
          "solid geometry joins the batch around text");
    hud::drawlist::image(f, 0, 0, 0, 10, 10, 0xffffffff);
    CHECK(f.batches.size() == 2 && f.batches[1].tex == 1, "an image starts a batch on its texture");
    hud::drawlist::push_clip(f, 5, 5, 100, 100);
    hud::drawlist::rect(f, 0, 0, 10, 10, 0xffffffff);
    CHECK(f.batches.size() == 3 && f.batches[2].clip == (hud::drawlist::Clip{5, 5, 105, 105}),
          "a clip starts a batch with its rect");
    hud::drawlist::push_clip(f, 50, 50, 200, 200);
    CHECK(f.clip == (hud::drawlist::Clip{50, 50, 105, 105}), "nested clips intersect");
    hud::drawlist::pop_clip(f);
    hud::drawlist::pop_clip(f);
    hud::drawlist::pop_clip(f);
    CHECK(f.clip == (hud::drawlist::Clip{0, 0, 1920, 1080}), "pops restore the frame clip and an extra pop is ignored");
    hud::drawlist::push_clip(f, 2000, 0, 10, 10);
    size_t n = f.verts.size();
    hud::drawlist::rect(f, 0, 0, 10, 10, 0xffffffff);
    CHECK(f.verts.size() == n, "nothing draws inside an empty clip");
    hud::drawlist::pop_clip(f);
}

static void test_transforms()
{
    hud::drawlist::Frame f = frame();
    const float move[6] = {1, 0, 0, 1, 100, 50};
    hud::drawlist::push_transform(f, move);
    hud::drawlist::rect(f, 0, 0, 10, 10, 0xffffffff);
    Bounds b = bounds(f);
    CHECK(b.x0 == 100 && b.y0 == 50 && b.x1 == 110 && b.y1 == 60, "a translate moves geometry");
    const float twice[6] = {2, 0, 0, 2, 0, 0};
    hud::drawlist::push_transform(f, twice);
    size_t at = f.verts.size();
    hud::drawlist::rect(f, 0, 0, 10, 10, 0xffffffff);
    b = bounds(f, at);
    CHECK(b.x0 == 100 && b.x1 == 120 && b.y1 == 70, "transforms compose: scale inside a translate");
    at = f.verts.size();
    hud::drawlist::polyline(f, std::array<float, 4>{0, 0, 10, 0}.data(), 2, 2, 0xffffffff, 0);
    b = bounds(f, at);
    CHECK(near(b.y1 - b.y0, 5), "stroke thickness scales with the transform (2 px at 2x is 4 px plus fringe)");
    hud::drawlist::pop_transform(f);
    hud::drawlist::pop_transform(f);
    float c = std::cos(hud::drawlist::PI / 2), s = std::sin(hud::drawlist::PI / 2);
    const float rot[6] = {c, s, -s, c, 0, 0};
    hud::drawlist::push_transform(f, rot);
    at = f.verts.size();
    hud::drawlist::rect(f, 0, 0, 20, 10, 0xffffffff);
    b = bounds(f, at);
    CHECK(near(b.x0, -10) && near(b.x1, 0) && near(b.y0, 0) && near(b.y1, 20), "a quarter turn rotates clockwise on screen");
    hud::drawlist::pop_transform(f);
    hud::drawlist::push_opacity(f, 0.5f);
    hud::drawlist::push_opacity(f, 0.5f);
    at = f.verts.size();
    hud::drawlist::rect(f, 0, 0, 10, 10, 0xffffffffu);
    CHECK((f.verts[at].rgba >> 24) == 64, "opacities multiply");
    hud::drawlist::pop_opacity(f);
    hud::drawlist::pop_opacity(f);
    at = f.verts.size();
    hud::drawlist::rect(f, 0, 0, 10, 10, 0xffffffffu);
    CHECK((f.verts[at].rgba >> 24) == 255, "popping restores full opacity");
}

static void test_layout_helpers()
{
    hud::drawlist::Frame f = frame(1920, 1080);
    float x, y, w, h;
    hud::drawlist::safe_area(f, &x, &y, &w, &h);
    CHECK(x == 67 && y == 38 && w == 1786 && h == 1004, "the safe area insets 3.5% each side");
    CHECK(hud::drawlist::ui_scale(f) == 1, "1080p is UI scale 1");
    CHECK(hud::drawlist::ui_scale(frame(3840, 2160)) == 2 && near(hud::drawlist::ui_scale(frame(3440, 1440)), 1440.0f / 1080),
          "4K is 2 and ultrawide follows the height");
}

static void test_nine_slice()
{
    hud::drawlist::Frame f = frame();
    hud::drawlist::image_nine(f, 2, 32, 32, 100, 100, 300, 120, 8, 8, 8, 8, 2, 0xffffffff);
    CHECK(f.verts.size() == 54, "a nine-slice panel is nine quads");
    CHECK(near(f.verts[1].x, 116) && near(f.verts[1].u, 0.25f), "corners keep their inset times scale and map to the inset UVs");
    Bounds b = bounds(f);
    CHECK(b.x0 == 100 && b.x1 == 400 && b.y1 == 220, "the panel fills its rectangle");
    hud::drawlist::Frame g = frame();
    hud::drawlist::image_nine(g, 2, 32, 32, 0, 0, 10, 10, 8, 8, 8, 8, 2, 0xffffffff);
    Bounds s = bounds(g);
    CHECK(s.x1 == 10 && s.y1 == 10, "insets shrink to fit a small panel");
}

static void test_cap()
{
    hud::drawlist::Frame f = frame();
    for (uint32_t i = 0; i < hud::drawlist::MAX_VERTS / 6 + 10; i++)
        hud::drawlist::rect(f, 0, 0, 1, 1, 0xffffffff);
    CHECK(f.verts.size() <= hud::drawlist::MAX_VERTS && f.dropped == 10,
          "primitives past the vertex cap are dropped and counted");
}

static void test_text_cache()
{
    hud::drawlist::Frame f = frame();
    hud::drawlist::TextStyle st;
    st.px = 24;
    hud::drawlist::text(f, 10, 10, st, "Lap 12 / 57");
    std::vector<hud::drawlist::Vertex> first = f.verts;
    CHECK(f.text_cache.misses == 1 && f.text_cache.hits == 0, "the first draw of a string lays it out");
    hud::drawlist::begin(f, 1920, 1080);
    hud::drawlist::text(f, 10, 10, st, "Lap 12 / 57");
    bool same = f.verts.size() == first.size();
    for (size_t i = 0; same && i < first.size(); i++)
        same = f.verts[i].x == first[i].x && f.verts[i].y == first[i].y && f.verts[i].u == first[i].u;
    CHECK(f.text_cache.hits == 1 && same, "a cached layout draws the same vertices");
    st.px = 25;
    hud::drawlist::text(f, 10, 10, st, "Lap 12 / 57");
    CHECK(f.text_cache.misses == 2, "another size is another layout");
    for (int i = 0; i < int(hud::drawlist::TEXT_CACHE_MAX) + 50; i++)
        hud::drawlist::text(f, 0, 0, st, std::to_string(i));
    for (uint64_t k = 0; k < hud::drawlist::TEXT_CACHE_KEEP + 2; k++)
        hud::drawlist::begin(f, 1920, 1080);
    CHECK(f.text_cache.map.size() <= hud::drawlist::TEXT_CACHE_MAX, "the cache drops layouts unused for a while once it is full");
}

static void test_input()
{
    using namespace hud::input;
    Snapshot s;
    std::vector<Event> ev = {{Ev::move, 0, 100, 50},     {Ev::down, SWOFTY_MOUSE_LEFT, 110, 60},
                             {Ev::wheel, 0, 1, 0},       {Ev::wheel, 0, 1, 0},
                             {Ev::chr, 'a', 0, 0},       {Ev::chr, 0x1b, 0, 0},
                             {Ev::key_down, 0x77, 0, 0}, {Ev::key_down, 0x77, 0, 0}};
    fold(s, ev, 2, 2);
    CHECK(s.x == 220 && s.y == 120, "client positions scale to framebuffer pixels");
    CHECK(s.buttons == SWOFTY_MOUSE_LEFT && s.pressed == SWOFTY_MOUSE_LEFT && s.wheel == 2, "presses and wheel notches fold");
    CHECK(s.chars.size() == 1 && s.chars[0] == 'a', "control characters are not text");
    CHECK(bit(s.keys_pressed, 0x77) && bit(s.keys_down, 0x77), "a key press is an edge and a held key");
    fold(s, {{Ev::up, SWOFTY_MOUSE_LEFT, 110, 60}}, 1, 1);
    CHECK(s.buttons == 0 && s.released == SWOFTY_MOUSE_LEFT && s.pressed == 0 && s.wheel == 0 && s.chars.empty(),
          "edges, wheel and text last one frame; held state carries over");
    CHECK(!bit(s.keys_pressed, 0x77) && bit(s.keys_down, 0x77), "a key held into the next frame is not pressed again");
    fold(s, {{Ev::key_down, 0x77, 0, 0}}, 1, 1);
    CHECK(!bit(s.keys_pressed, 0x77), "auto-repeat of a held key is not a new press");
    fold(s, {{Ev::key_down, 0x08, 0, 0}, {Ev::key_down, 0x08, 0, 0}}, 1, 1);
    CHECK(bit(s.keys_typed, 0x08) && bit(s.keys_pressed, 0x08), "keys_typed includes the first press");
    fold(s, {{Ev::key_down, 0x08, 0, 0}}, 1, 1);
    CHECK(bit(s.keys_typed, 0x08) && !bit(s.keys_pressed, 0x08), "auto-repeat shows in keys_typed only");
    PadRaw pads[4] = {};
    pads[1] = {true, SWOFTY_PAD_A, 0, 255, 0, 32767, 0, 0};
    fold_pads(s, pads, 4, 1000);
    CHECK(s.pad_connected == 2 && (s.pad_pressed & SWOFTY_PAD_A) && s.pad_rt == 1 && s.pad_ly == 1,
          "a connected pad reports buttons, triggers and the stick");
    CHECK((s.pad_buttons & SWOFTY_PAD_UP) && (s.pad_pressed & SWOFTY_PAD_UP), "the left stick past half way holds the d-pad");
    fold_pads(s, pads, 4, 1100);
    CHECK(!(s.pad_pressed & (SWOFTY_PAD_A | SWOFTY_PAD_UP)), "held buttons do not press again at once");
    fold_pads(s, pads, 4, 1400);
    CHECK((s.pad_pressed & SWOFTY_PAD_UP) && !(s.pad_pressed & SWOFTY_PAD_A), "a held direction repeats after 400 ms");
    fold_pads(s, pads, 4, 1450);
    CHECK(!(s.pad_pressed & SWOFTY_PAD_UP), "and not again before 90 ms");
    fold_pads(s, pads, 4, 1500);
    CHECK((s.pad_pressed & SWOFTY_PAD_UP), "then every 90 ms");
    pads[1].ly = 3000;
    pads[1].buttons = 0;
    fold_pads(s, pads, 4, 1600);
    CHECK(s.pad_ly == 0 && !(s.pad_buttons & SWOFTY_PAD_UP), "small stick moves sit in the deadzone");
    Utf16 u;
    CHECK(u.push(0xd83c) == 0 && u.push(0xdfce) == 0x1f3ce && u.push('x') == 'x', "surrogate pairs join into one code point");
    Focus f;
    CHECK(f.take("a", true, 0) && f.held() && f.owner == "a", "an addon takes focus");
    CHECK(!f.take("b", false, 10) && f.owner == "a", "another addon cannot release it");
    CHECK(f.take("b", true, 20) && f.owner == "b", "taking focus moves it to the newest taker");
    f.painted("b", 1000);
    CHECK(!f.expire(2500, 2000) && f.expire(3001, 2000) && !f.held(), "focus lapses after 2 s without a paint");
    s.chars = {'q'};
    s.wheel = 1;
    s.buttons = SWOFTY_MOUSE_LEFT;
    s.pressed = SWOFTY_MOUSE_LEFT;
    s.released = SWOFTY_MOUSE_RIGHT;
    s.joy_connected = 1;
    s.joy_buttons = s.joy_pressed = 1u << 3;
    SwoftyInput in{};
    in.size = sizeof in;
    view(s, f, "a", in);
    CHECK(!in.focused && in.x == 110 && in.char_count == 0 && in.wheel == 0 && in.size == sizeof in,
          "without focus an addon sees no wheel and no text");
    CHECK(in.buttons == SWOFTY_MOUSE_LEFT && in.pressed == SWOFTY_MOUSE_LEFT && in.released == SWOFTY_MOUSE_RIGHT,
          "without focus every addon sees the mouse buttons");
    CHECK(in.joy_connected == 1 && in.joy_buttons == 1u << 3 && in.joy_pressed == 1u << 3 && in.pad_connected == 2,
          "without focus every addon sees the pads and game controllers");
    SwoftyInput other{};
    other.size = sizeof other;
    view(s, f, "b", other);
    CHECK(other.pressed == SWOFTY_MOUSE_LEFT && other.joy_pressed == 1u << 3, "and so does a second addon in the same frame");
    f.take("a", true, 0);
    view(s, f, "a", in);
    CHECK(in.focused && in.buttons == SWOFTY_MOUSE_LEFT && in.char_count == 1 && in.chars[0] == 'q' && in.wheel == 1 &&
              in.joy_pressed == 1u << 3,
          "the focus holder sees buttons, wheel, text and game controllers");
    view(s, f, "b", in);
    CHECK(!in.focused && in.x == -1 && in.keys_down[0x77 >> 3] == 0 && in.buttons == 0 && in.pressed == 0 &&
              in.joy_pressed == 0 && in.joy_connected == 0 && in.pad_pressed == 0,
          "other addons see nothing while one holds focus");
}

static void test_joy()
{
    using namespace hud::input;
    uint8_t state2[DIJOYSTATE2_SIZE] = {}, state1[DIJOYSTATE_SIZE] = {};
    state2[0] = 0x80;
    state2[DIJOY_BUTTONS_AT + 0] = 0x80;
    state2[DIJOY_BUTTONS_AT + 5] = 0x81;
    state2[DIJOY_BUTTONS_AT + 6] = 0x7f;
    state2[DIJOY_BUTTONS_AT + 31] = 0x80;
    state2[DIJOY_BUTTONS_AT + 32] = 0x80;
    uint32_t mask = 7;
    CHECK(joy_mask(state2, sizeof state2, mask) && mask == (1u | 1u << 5 | 1u << 31),
          "a DIJOYSTATE2 gives its first 32 buttons by the 0x80 bit, not its axes or later buttons");
    state1[DIJOY_BUTTONS_AT + 2] = 0x80;
    CHECK(joy_mask(state1, sizeof state1, mask) && mask == 1u << 2, "a DIJOYSTATE gives its 32 buttons");
    mask = 7;
    CHECK(!joy_mask(state2, 256, mask) && !joy_mask(state2, 16, mask) && !joy_mask(nullptr, DIJOYSTATE2_SIZE, mask) && mask == 7,
          "keyboard and mouse states are not joystick states");

    JoyDevices d;
    Snapshot s;
    JoyRead r = d.read(0x1000, 1u << 4, 100);
    CHECK(r.fresh && r.slot == 0 && r.went_down == 0, "a device's first read is not a press, even with a button held");
    fold_joy(s, d, 110);
    CHECK(s.joy_connected == 1 && s.joy_buttons == 1u << 4 && s.joy_pressed == 0, "a read device is connected and holds");
    r = d.read(0x1000, 1u << 4 | 1u << 1, 120);
    CHECK(!r.fresh && r.went_down == 1u << 1, "a button that goes down is a press");
    r = d.read(0x1000, 1u << 4, 130);
    CHECK(r.went_down == 0, "a release is not a press");
    fold_joy(s, d, 140);
    CHECK(s.joy_pressed == 1u << 1 && s.joy_buttons == 1u << 4, "a press released before the frame still shows once");
    fold_joy(s, d, 150);
    CHECK(s.joy_pressed == 0, "and only in one frame");
    r = d.read(0x2000, 0, 160);
    d.read(0x2000, 1u << 9, 170);
    fold_joy(s, d, 180);
    CHECK(r.slot == 1 && s.joy_connected == 3 && s.joy_pressed == 1u << 9 && s.joy_buttons == (1u << 4 | 1u << 9),
          "two devices take two slots and their buttons are ORed");
    d.read(0x2000, 0, 3000);
    fold_joy(s, d, 3000);
    CHECK(s.joy_connected == 2 && s.joy_buttons == 0, "a device not read for 2 s is no longer connected");
    r = d.read(0x3000, 1u << 2, 6000);
    CHECK(r.fresh && r.slot == 0, "a new device takes the slot of one unread for 5 s");
    for (uintptr_t dev = 0x4000; dev < 0x4000 + JOY_SLOTS * 0x100; dev += 0x100)
        r = d.read(dev, 0, 6100);
    CHECK(r.slot == -1, "a device past the last slot is not recorded");
}

static void test_registry()
{
    hud::drawlist::Registry reg;
    CHECK(reg.add(nullptr, nullptr, "a") == 0, "on_paint with a null callback yields no token");
    CHECK(reg.count() == 0, "a refused registration is not stored");
    uint32_t a = reg.add(paint_box, nullptr, "a");
    uint32_t b = reg.add(paint_nothing, nullptr, "b");
    CHECK(a != 0 && b != 0 && a != b, "two registrations get distinct non-zero tokens");
    CHECK(!reg.remove(9999), "removing an unknown token fails");
    CHECK(reg.remove(a), "removing a known token succeeds");
    CHECK(reg.count() == 1, "remove drops exactly one subscription");
    CHECK(!reg.remove(a), "a token cannot be removed twice");
}

static void test_build_dispatch()
{
    hud::drawlist::Registry reg;
    reg.add(paint_box, reinterpret_cast<void *>(intptr_t(7)), "a");
    reg.add(paint_box, reinterpret_cast<void *>(intptr_t(1)), "b");
    hud::drawlist::Frame f;
    hud::drawlist::build(reg.subs(), f, 1920, 1080);
    CHECK(f.width == 1920 && f.height == 1080, "build records the drawable size for size()");
    CHECK(f.verts.size() == 6 + 5 * 6 + 6 + 6, "both callbacks ran: a rect and their text each");
    hud::drawlist::build(reg.subs(), f, 800, 600);
    CHECK(f.verts.size() == 48 && f.width == 800, "each frame rebuilds the vertices from scratch");
    hud::drawlist::Registry leaky;
    leaky.add(paint_leaky, nullptr, "a");
    leaky.add(paint_after, nullptr, "b");
    hud::drawlist::build(leaky.subs(), f, 1920, 1080);
    Bounds b = bounds(f);
    CHECK(f.verts.size() == 6 && b.x0 == 50 && (f.verts[0].rgba >> 24) == 255 && f.batches[0].clip.x1 == 1920,
          "one callback's unpopped clip, opacity and transform do not reach the next");
    hud::drawlist::build(reg.subs(), f, 1920, 1080, {"b"});
    CHECK(f.verts.size() == 6 + 5 * 6, "an owner in the overlay_off list is skipped at draw time");
    hud::drawlist::build(reg.subs(), f, 1920, 1080, {"a", "b"});
    CHECK(f.verts.empty(), "every listed owner is skipped");
}

static void test_image_registry()
{
    hud::drawlist::Registry reg;
    int first = reg.intern_image("logo");
    int again = reg.intern_image("logo");
    int other = reg.intern_image("flag");
    CHECK(first == 0 && again == 0, "interning the same id twice returns the same slot");
    CHECK(other == 1, "a new id gets a new slot");
    CHECK(reg.find_image("logo") == 0, "find_image returns a registered slot");
    CHECK(reg.find_image("missing") == -1, "find_image returns -1 for an unknown id");
    CHECK(reg.image_count() == 2, "two distinct images registered");
    int set = reg.set_image("logo", 2, 1, std::vector<uint8_t>(8, 255));
    CHECK(set == 0 && reg.image(0)->width == 2 && reg.image(0)->generation == 1,
          "set_image keeps the slot and bumps the generation");
    reg.set_image("logo", 2, 1, std::vector<uint8_t>(8, 0));
    CHECK(reg.image(0)->generation == 2, "reloading an id bumps it again so the renderer uploads it");

    constexpr auto capacity = hud::drawlist::TEXTURE_SLOTS - 1;
    for (uint32_t i = 2; i < capacity; ++i)
        CHECK(reg.set_image("badge" + std::to_string(i), 1, 1, std::vector<uint8_t>(4, 255)) == int(i),
              "the renderer and registry accept the same image slots");
    CHECK(reg.set_image("overflow", 1, 1, std::vector<uint8_t>(4, 255)) < 0 && reg.image_count() == capacity,
          "an image past the cap leaves no registry entry");
    CHECK(reg.add_page("font overflow", 1, 1) < 0 && reg.image_count() == capacity, "font pages also respect the shared cap");
    CHECK(reg.set_image("logo", 1, 1, std::vector<uint8_t>(4, 255)) == first && reg.image(0)->generation == 3,
          "reloading an existing image still works at capacity");
}

static void test_image_decode()
{
    std::vector<uint8_t> rgb = {255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255};
    std::string png = hud::png::encode_rgb(rgb.data(), 2, 2);
    hud::img::Pixels px;
    std::string why;
    CHECK(hud::img::decode(png, px, why) && px.width == 2 && px.height == 2 && px.rgba[0] == 255 && px.rgba[5] == 255 &&
              px.rgba[3] == 255,
          "a PNG decodes to RGBA rows");
    CHECK(!hud::img::decode("not an image", px, why) && !why.empty(), "a file that is not an image says why");
    std::string dds(128 + 8, '\0');
    auto put = [&](size_t at, uint32_t v) { memcpy(&dds[at], &v, 4); };
    memcpy(&dds[0], "DDS ", 4);
    put(4, 124), put(12, 1), put(16, 2), put(80, 0x41), put(88, 32);
    put(92, 0x00ff0000), put(96, 0x0000ff00), put(100, 0x000000ff), put(104, 0xff000000);
    put(128, 0x80ff0000), put(132, 0xff00ff00);
    CHECK(hud::img::decode(dds, px, why) && px.width == 2 && px.rgba[0] == 128 && px.rgba[3] == 128 && px.rgba[5] == 255,
          "an uncompressed A8R8G8B8 DDS decodes and premultiplies");
    put(84, 0x31545844), put(80, 0x4);
    CHECK(!hud::img::decode(dds, px, why), "a compressed DDS is refused");
    hud::img::Pixels atlas;
    CHECK(hud::img::grey(hud::font::ATLAS_PNG, hud::font::ATLAS_PNG_SIZE, atlas) && atlas.width == uint32_t(hud::font::ATLAS_W) &&
              atlas.height == uint32_t(hud::font::ATLAS_H),
          "the embedded font atlas decodes at its stated size");
}

// A CPU rasteriser for the draw list: the same blend and SDF maths as the overlay's pixel shader, so
// a test scene can be looked at without the game.
static void raster(const hud::drawlist::Frame &f, const hud::img::Pixels &atlas, std::vector<float> &px, int W, int H)
{
    auto sample = [&](float u, float v) {
        float x = u * atlas.width - 0.5f, y = v * atlas.height - 0.5f;
        int x0 = int(std::floor(x)), y0 = int(std::floor(y));
        float fx = x - x0, fy = y - y0;
        auto at = [&](int xx, int yy) {
            xx = std::clamp(xx, 0, int(atlas.width) - 1), yy = std::clamp(yy, 0, int(atlas.height) - 1);
            return atlas.rgba[size_t(yy) * atlas.width + size_t(xx)] / 255.0f;
        };
        return (at(x0, y0) * (1 - fx) + at(x0 + 1, y0) * fx) * (1 - fy) +
               (at(x0, y0 + 1) * (1 - fx) + at(x0 + 1, y0 + 1) * fx) * fy;
    };
    for (const hud::drawlist::Batch &b : f.batches)
        for (uint32_t t = b.first; t + 2 < b.first + b.count; t += 3) {
            const hud::drawlist::Vertex &a = f.verts[t], &bb = f.verts[t + 1], &c = f.verts[t + 2];
            float area = (bb.x - a.x) * (c.y - a.y) - (bb.y - a.y) * (c.x - a.x);
            if (std::fabs(area) < 1e-8f)
                continue;
            int x0 = std::max(int(std::floor(std::min({a.x, bb.x, c.x}))), int(b.clip.x0));
            int x1 = std::min(int(std::ceil(std::max({a.x, bb.x, c.x}))), std::min(W, int(std::ceil(b.clip.x1))));
            int y0 = std::max(int(std::floor(std::min({a.y, bb.y, c.y}))), int(b.clip.y0));
            int y1 = std::min(int(std::ceil(std::max({a.y, bb.y, c.y}))), std::min(H, int(std::ceil(b.clip.y1))));
            float dudx = 0, dudy = 0;
            {
                float w1x = (c.y - a.y) / area, w2x = -(bb.y - a.y) / area;
                float w1y = -(c.x - a.x) / area, w2y = (bb.x - a.x) / area;
                dudx = (bb.u - a.u) * w1x + (c.u - a.u) * w2x;
                dudy = (bb.u - a.u) * w1y + (c.u - a.u) * w2y;
            }
            for (int y = std::max(y0, 0); y < y1; y++)
                for (int x = std::max(x0, 0); x < x1; x++) {
                    float px_ = x + 0.5f, py = y + 0.5f;
                    float w1 = ((px_ - a.x) * (c.y - a.y) - (py - a.y) * (c.x - a.x)) / area;
                    float w2 = ((bb.x - a.x) * (py - a.y) - (bb.y - a.y) * (px_ - a.x)) / area;
                    float w0 = 1 - w1 - w2;
                    if (w0 < -1e-6f || w1 < -1e-6f || w2 < -1e-6f)
                        continue;
                    float col[4];
                    for (int k = 0; k < 4; k++)
                        col[k] = (((a.rgba >> (8 * k)) & 0xff) * w0 + ((bb.rgba >> (8 * k)) & 0xff) * w1 +
                                  ((c.rgba >> (8 * k)) & 0xff) * w2) /
                                 255.0f;
                    float u = a.u * w0 + bb.u * w1 + c.u * w2, v = a.v * w0 + bb.v * w1 + c.v * w2;
                    float tex[4] = {1, 1, 1, 1};
                    uint32_t kind = a.mode & 0xff;
                    if (kind == hud::drawlist::SDF) {
                        float d = sample(u, v);
                        float fw =
                            std::max((std::fabs(dudx) + std::fabs(dudy)) * atlas.width / (2 * hud::font::SPREAD) * 2, 1e-5f);
                        float e = 0.5f - float((a.mode >> 8) & 255) / 510.0f;
                        float h = fw * (0.5f + float((a.mode >> 16) & 255) / 16.0f);
                        float tt = std::clamp((d - (e - h)) / (2 * h), 0.0f, 1.0f);
                        float al = tt * tt * (3 - 2 * tt);
                        tex[0] = tex[1] = tex[2] = tex[3] = al;
                    } else if (kind == hud::drawlist::IMAGE) {
                        bool check = (int(u * 8) + int(v * 8)) % 2;
                        tex[0] = check ? 1 : 0.2f, tex[1] = 0.6f, tex[2] = check ? 0.2f : 1, tex[3] = 1;
                    }
                    float sa = tex[3] * col[3];
                    float *d = &px[(size_t(y) * W + x) * 3];
                    for (int k = 0; k < 3; k++)
                        d[k] = tex[k] * col[k] * col[3] + d[k] * (1 - sa);
                }
        }
}

static void scene(hud::drawlist::Frame &f)
{
    float s = hud::drawlist::ui_scale(f);
    float sx, sy, sw, sh;
    hud::drawlist::safe_area(f, &sx, &sy, &sw, &sh);
    hud::drawlist::rect_outline(f, sx, sy, sw, sh, 1, 0xffffff40);
    hud::drawlist::rect_gradient(f, sx, sy, 520 * s, 400 * s, 14 * s, 0x15151cf0, 0x2a2a38e0, SWOFTY_GRADIENT_VERTICAL);
    hud::drawlist::rect_rounded_outline(f, sx, sy, 520 * s, 400 * s, 14 * s, 2 * s, 0xe10600ff);
    hud::drawlist::TextStyle t;
    t.rgba = 0xffffffff;
    float y = sy + 12 * s;
    for (float px : {12.0f, 18.0f, 24.0f, 36.0f, 48.0f, 72.0f}) {
        t.px = px * s;
        char buf[64];
        snprintf(buf, sizeof buf, "%g px AVATAR \xc3\x9c\x62\x65r 1:23.456", px);
        hud::drawlist::text(f, sx + 16 * s, y, t, buf);
        y += t.px * 1.3f;
    }
    float cx = sx + 700 * s, cy = sy + 170 * s;
    hud::drawlist::circle(f, cx, cy, 120 * s, 0x000000a0);
    hud::drawlist::arc(f, cx, cy, 100 * s, 0.75f * hud::drawlist::PI, 2.25f * hud::drawlist::PI, 14 * s, 0xffffff30);
    hud::drawlist::arc(f, cx, cy, 100 * s, 0.75f * hud::drawlist::PI, 1.7f * hud::drawlist::PI, 14 * s, 0xe10600ff);
    hud::drawlist::circle_outline(f, cx, cy, 120 * s, 2 * s, 0xffffffc0);
    hud::drawlist::TextStyle g;
    g.px = 56 * s;
    g.align = SWOFTY_TEXT_CENTER | SWOFTY_TEXT_MIDDLE;
    g.outline_rgba = 0x000000ff;
    g.outline_px = 2 * s;
    hud::drawlist::text(f, cx, cy, g, "287");
    std::vector<float> line;
    for (int i = 0; i <= 60; i++)
        line.insert(line.end(), {sx + 900 * s + i * 8 * s, sy + 170 * s + std::sin(i * 0.3f) * 60 * s});
    hud::drawlist::polyline(f, line.data(), uint32_t(line.size() / 2), 3 * s, 0x00d2beff, 0);
    const float rot = 0.3f;
    float c = std::cos(rot), sn = std::sin(rot), ox = sx + 1100 * s, oy = sy + 400 * s;
    const float m[6] = {c, sn, -sn, c, ox - c * ox + sn * oy, oy - sn * ox - c * oy};
    hud::drawlist::push_transform(f, m);
    hud::drawlist::rect_rounded(f, ox - 100 * s, oy - 30 * s, 200 * s, 60 * s, 30 * s, 0x2d9affd0);
    hud::drawlist::TextStyle r;
    r.px = 28 * s;
    r.align = SWOFTY_TEXT_CENTER | SWOFTY_TEXT_MIDDLE;
    hud::drawlist::text(f, ox, oy, r, "ROTATED");
    hud::drawlist::pop_transform(f);
    hud::drawlist::push_clip(f, sx, sy + 430 * s, 300 * s, 60 * s);
    hud::drawlist::TextStyle w;
    w.px = 40 * s;
    w.shadow_rgba = 0x000000c0;
    w.shadow_dx = w.shadow_dy = 3 * s;
    w.shadow_blur = 4 * s;
    hud::drawlist::text(f, sx, sy + 430 * s, w, "Clipped text runs past its box");
    hud::drawlist::pop_clip(f);
    hud::drawlist::push_opacity(f, 0.5f);
    hud::drawlist::image(f, 0, sx + 340 * s, sy + 430 * s, 120 * s, 120 * s, 0xffffffff);
    hud::drawlist::pop_opacity(f);
    hud::drawlist::image_nine(f, 0, 64, 64, sx + 480 * s, sy + 430 * s, 300 * s, 120 * s, 16, 16, 16, 16, s, 0xffffffff);
}

static void test_scene(const char *out_dir)
{
    hud::img::Pixels atlas;
    hud::img::grey(hud::font::ATLAS_PNG, hud::font::ATLAS_PNG_SIZE, atlas);
    hud::drawlist::Frame f = frame(1920, 1080);
    scene(f);
    CHECK(f.verts.size() > 1000 && !f.dropped, "the probe scene tessellates");
    if (!out_dir)
        return;
    int W = 1920, H = 1080;
    std::vector<float> px(size_t(W) * H * 3);
    for (int y = 0; y < H; y++)
        for (int x = 0; x < W; x++) {
            float *p = &px[(size_t(y) * W + x) * 3];
            p[0] = p[1] = p[2] = (x / 64 + y / 64) % 2 ? 0.35f : 0.45f;
        }
    raster(f, atlas, px, W, H);
    std::vector<uint8_t> rgb(px.size());
    for (size_t i = 0; i < px.size(); i++)
        rgb[i] = uint8_t(std::clamp(px[i], 0.0f, 1.0f) * 255 + 0.5f);
    std::string png = hud::png::encode_rgb(rgb.data(), W, H);
    std::string path = std::string(out_dir) + "/hud-scene.png";
    if (FILE *fp = fopen(path.c_str(), "wb")) {
        fwrite(png.data(), 1, png.size(), fp);
        fclose(fp);
        printf("wrote %s\n", path.c_str());
    }
}

static void test_guard()
{
    using namespace hud::arm_policy;
    CHECK(fg_module("sl.dlss_g.dll") && fg_module("C:\\Games\\F1 25\\NVNGX_DLSSG.DLL"), "dlss frame generation modules count");
    CHECK(fg_module("amd_fidelityfx_dx12.dll") && fg_module("libxess_fg.dll"), "fsr and xess frame generation modules count");
    CHECK(!fg_module("sl.interposer.dll") && !fg_module("nvngx_dlss.dll") && !fg_module("F1_25.exe"),
          "the interposer, dlss super resolution and the game do not");
    CHECK(fg_in({"swofty_core.dll", "sl.interposer.dll", "F1_25.exe"}).empty(), "a plain creation stack has no frame generation");
    CHECK(fg_in({"swofty_core.dll", "nvngx_dlssg.dll", "sl.dlss_g.dll", "F1_25.exe"}) == "nvngx_dlssg.dll",
          "the innermost frame generation module is named");
    CHECK(fg_in({"sl.dlss_g.dll", "sl.interposer.dll", "F1_25.exe"}).empty() &&
              streamline_in({"sl.dlss_g.dll", "sl.interposer.dll", "F1_25.exe"}),
          "streamline's frame generation hook alone is not a frame generation swapchain");
    CHECK(streamline_caller("C:\\Games\\F1 25\\sl.common.dll") && streamline_caller("SL.INTERPOSER.DLL") &&
              streamline_caller("sl.dlss_g.dll") && !streamline_caller("F1_25.exe") && !streamline_caller("medal-hook64-v2.dll"),
          "streamline's modules are read off the module that calls Present");
    CHECK(learned_fg(true, "").empty() && learned_fg(false, "") == "a non-direct present queue" &&
              learned_fg(true, "nvngx_dlssg.dll") == "nvngx_dlssg.dll (calls Present)",
          "a queue read from a swapchain is drawn on only when it is direct and no frame generation module presents");
    CHECK(streamline_result_ok(0) && !streamline_result_ok(1) && !streamline_result_ok(-1),
          "only sl::Result::eOk (0) lets the native swapchain be used");
    std::string hw = "<x>\n\t<antialiasing taa=\"true\" dlss=\"false\" />\n\t<frame_gen mode=\"0\" />\n\t"
                     "<multi_frame_gen value=\"0\" />\n</x>";
    FgSetting fs = fg_setting(hw);
    CHECK(fs.known && fs.mode == 0 && fs.multi == 0 && !fs.on(), "frame_gen mode 0 reads as off");
    fs = fg_setting("<frame_gen mode=\"1\" /><multi_frame_gen value=\"2\" />");
    CHECK(fs.known && fs.mode == 1 && fs.multi == 2 && fs.on(), "frame_gen mode 1 reads as on");
    CHECK(fg_setting("<frame_gen />").on() && fg_setting("").on(), "a missing frame_gen mode reads as on");
    CHECK(before_fg_wanted(-1, fg_setting("<frame_gen mode=\"1\" />")) &&
              before_fg_wanted(-1, fg_setting("<frame_gen mode=\"3\" />")),
          "drawing before frame generation is on by default when the game has frame generation on");
    CHECK(!before_fg_wanted(-1, fg_setting(hw)) && !before_fg_wanted(-1, fg_setting("")),
          "drawing before frame generation stays off when frame generation is off or the setting can't be read");
    CHECK(!before_fg_wanted(0, fg_setting("<frame_gen mode=\"1\" />")) && before_fg_wanted(1, fg_setting(hw)),
          "SWOFTY_OVERLAY_FG and \"overlay_fg\" override the game's setting");
    CHECK(hdr_mode("<resolution>\n\t\t\t<hdr mode=\"1\" peakNits=\"1000\" />") == 1 && hdr_mode("<x/>") == -1,
          "the game's hdr mode reads from hardware settings");
    CHECK(output_for(24, 12, 0) == HDR10_PQ && output_for(24, 0, 1) == SDR && output_for(24, COLOR_SPACE_UNSET, 1) == HDR10_PQ &&
              output_for(24, COLOR_SPACE_UNSET, 0) == SDR && output_for(24, COLOR_SPACE_UNSET, -1) == SDR,
          "a 10-bit swapchain is HDR10 from SetColorSpace1, or from the game's hdr mode when no colour space was set");
    CHECK(output_for(10, COLOR_SPACE_UNSET, 0) == SCRGB && output_for(10, 12, 0) == HDR10_PQ && output_for(28, 12, 1) == SDR,
          "fp16 is scRGB unless PQ was set, and 8-bit is SDR");
    CHECK(chain({"swofty_core.dll", "dxgi.dll", "sl.interposer.dll", "sl.interposer.dll", "", "F1_25.exe", "KERNEL32.DLL"},
                "swofty_core.dll", "dxgi.dll") == "sl.interposer.dll <- F1_25.exe <- KERNEL32.DLL",
          "the caller chain drops the core, the implementation, repeats and unknown frames");
    CHECK(chain({"swofty_core.dll"}, "swofty_core.dll", "") == "unknown", "an empty chain reads unknown");
    CHECK(!removal_after_draw(5000, 0), "a removal with no overlay draw is not attributed");
    CHECK(removal_after_draw(15000, 10000), "a removal 5 s after a draw is attributed");
    CHECK(removal_after_draw(20000, 10000) && !removal_after_draw(20001, 10000), "the window is 10 s");
    CHECK(device_hooks_wanted_for({"C:\\Windows\\System32\\NvPresent64.dll", "F1_25.exe"}) &&
              present_layer_in({"swofty_core.dll", "NVPRESENT64.DLL"}) == "NvPresent64.dll",
          "the NVIDIA app's present layer in the process wants the device hooks");
    CHECK(!device_hooks_wanted_for({"sl.interposer.dll", "sl.common.dll", "RTSSHooks64.dll", "F1_25.exe"}) &&
              !device_hooks_wanted_for({}),
          "Streamline, RivaTuner and the game alone do not");
    int direct = 0, compute = 1, copy = 2;
    void *a = &direct, *b = &compute, *c = &copy, *d = &a;
    std::vector<ExecSeen> execs;
    CHECK(!present_queue_from_execs(execs, 7), "no queue has executed yet");
    execs = {{a, direct, 7, 100}, {b, direct, 9, 200}};
    CHECK(present_queue_from_execs(execs, 7)->queue == a,
          "the direct queue on the presenting thread beats a newer one on another thread");
    CHECK(present_queue_from_execs(execs, 5)->queue == b,
          "with no queue on the presenting thread the most recent direct queue wins");
    execs = {{a, direct, 7, 100}, {c, direct, 7, 300}, {b, compute, 7, 400}, {d, copy, 7, 500}};
    CHECK(present_queue_from_execs(execs, 7)->queue == c, "the newest direct queue on the thread wins over an older one");
    execs = {{b, compute, 7, 400}, {d, copy, 7, 500}};
    CHECK(!present_queue_from_execs(execs, 7), "compute and copy queues are never the present queue");

    std::vector<std::string> dlssg = {"F1_25.exe",     "sl.interposer.dll", "VERSION.dll",    "swofty_core.dll",
                                      "sl.common.dll", "sl.dlss.dll",       "nvngx_dlss.dll", "NVNGX_DLSSG.DLL",
                                      "sl.dlss_g.dll", "sl.pcl.dll",        "sl.reflex.dll",  "dxgi.dll"};
    OnDemandArm on = on_demand_arm(dlssg, "dxgi.dll", -1);
    CHECK(on.arms() && on.source == "nvngx_dlssg.dll, sl.dlss_g.dll, sl.interposer.dll" && on.refused.empty(),
          "DLSS Frame Generation through Streamline arms the device hooks for a swapchain dxgi.dll presents");
    CHECK(on_demand_arm(dlssg, "C:\\Windows\\System32\\nvngx_dlssg.dll", -1).arms() &&
              on_demand_arm(dlssg, "sl.common.dll", -1).arms() && on_demand_arm(dlssg, "", -1).arms(),
          "so does one DLSS Frame Generation, Streamline or an unknown module presents");
    CHECK(on_demand_arm({"F1_25.exe", "NvPresent64.dll", "sl.interposer.dll"}, "NvPresent64.dll", -1).source ==
              "NvPresent64.dll, sl.interposer.dll",
          "the NVIDIA app's present layer is named first");
    CHECK(on_demand_arm({"F1_25.exe", "sl.interposer.dll"}, "sl.interposer.dll", -1).source == "sl.interposer.dll",
          "Streamline alone names its interposer");
    CHECK(on_demand_arm(dlssg, "dxgi.dll", 1).arms(), "SWOFTY_OVERLAY_FG=1 leaves the on-demand arming on");
    on = on_demand_arm(dlssg, "dxgi.dll", 0);
    CHECK(!on.arms() && on.refused == "SWOFTY_OVERLAY_FG=0 / \"overlay_fg\": false",
          "SWOFTY_OVERLAY_FG=0 / \"overlay_fg\": false keeps the device hooks off");
    std::vector<std::string> amd = {
        "F1_25.exe",      "sl.interposer.dll", "amd_fidelityfx_dx12.dll", "amd_fidelityfx_framegeneration_dx12.dll",
        "libxess_fg.dll", "dxgi.dll"};
    on = on_demand_arm(amd, "amd_fidelityfx_dx12.dll", -1);
    CHECK(!on.arms() && on.refused == "amd_fidelityfx_dx12.dll presents it (AMD's or Intel's frame generation)",
          "FidelityFX calling Present keeps the device hooks off");
    CHECK(!on_demand_arm(amd, "C:\\Games\\ffx_frameinterpolation_x64.dll", -1).arms() &&
              !on_demand_arm(amd, "libxess_fg.dll", -1).arms() &&
              !on_demand_arm(amd, "dlssg_to_fsr3_amd_is_better.dll", -1).arms(),
          "so do FSR 3 frame interpolation, XeSS frame generation and the DLSS-G to FSR 3 swap");
    on = on_demand_arm({"F1_25.exe", "dxgi.dll", "medal-hook64-v2.dll"}, "medal-hook64-v2.dll", -1);
    CHECK(!on.arms() && on.refused == "no NVIDIA frame generation, Streamline or present layer module is in the process",
          "with no NVIDIA module in the process the device hooks stay off");

    CHECK(unread_queue_step(false, false, false) == UnreadQueue::Arm, "the first unreadable queue asks to arm");
    CHECK(unread_queue_step(false, false, true) == UnreadQueue::Arm,
          "a queue seen while only ExecuteCommandLists is hooked still asks to arm the device set");
    CHECK(unread_queue_step(false, true, false) == UnreadQueue::Refuse &&
              unread_queue_step(false, true, true) == UnreadQueue::Refuse,
          "a swapchain is refused once the arming was asked and ExecuteCommandLists is still not hooked");
    CHECK(unread_queue_step(true, false, false) == UnreadQueue::Wait &&
              unread_queue_step(true, false, true) == UnreadQueue::Learn,
          "device hooks armed at start wait for, then learn, the queue without asking");
    CHECK(unread_queue_step(true, true, false) == UnreadQueue::Wait && unread_queue_step(true, true, true) == UnreadQueue::Learn,
          "device hooks armed on demand wait for, then learn, the queue");

    {
        bool exec_hooked = false, asked = false;
        int asks = 0;
        std::vector<ExecSeen> seen;
        auto frame = [&](uint32_t tid, bool arms) -> const ExecSeen * {
            UnreadQueue step = unread_queue_step(exec_hooked, asked, false);
            if (step == UnreadQueue::Arm) {
                asked = true;
                asks++;
                exec_hooked = arms;
                step = unread_queue_step(exec_hooked, asked, false);
            }
            if (step == UnreadQueue::Refuse)
                return nullptr;
            const ExecSeen *q = present_queue_from_execs(seen, tid);
            return unread_queue_step(true, asked, q != nullptr) == UnreadQueue::Learn ? q : nullptr;
        };
        CHECK(!frame(2368, true) && exec_hooked && asked, "frame 1 arms ExecuteCommandLists and draws nothing");
        seen = {{b, compute, 2368, 1000}, {a, direct, 2368, 1010}, {c, direct, 4410, 1012}};
        const ExecSeen *q = frame(2368, true);
        CHECK(q && q->queue == a, "frame 2 learns the direct queue that executed on the presenting thread");
        Gate g = gate_for_swapchain(learned_fg(true, ""), streamline_caller("dxgi.dll"), [] { return false; });
        CHECK(draws_at_present(g), "a swapchain dxgi.dll presents draws at Present on that queue, with no back buffer "
                                   "names the late device hooks missed");
        CHECK(frame(2368, true) == q && asks == 1, "later frames keep the queue without asking again");
        exec_hooked = asked = false;
        asks = 0;
        seen.clear();
        CHECK(!frame(2368, false) && !frame(2368, false) && asks == 1, "a failed arming refuses the swapchain and asks once");
    }

    {
        int presenting = 0, dispatched = 0;
        auto present = [&](auto &&inner) {
            if (!dispatches_present(presenting))
                return;
            presenting++;
            dispatched++;
            inner();
            presenting--;
        };
        auto present1 = [&] { present([] {}); };
        present([&] { present1(); });
        CHECK(dispatched == 1 && presenting == 0, "a Present that calls Present1 inside it dispatches the frame once");
        present1();
        present1();
        CHECK(dispatched == 3, "each Present1 a frame generation swapchain makes on its own is dispatched");
    }
    CHECK(gate_for_swapchain("libxess_fg.dll (calls Present)", false, false, [] { return true; }) == Gate::FrameGenNamed &&
              gate_for_swapchain("nvngx_dlssg.dll (calls Present)", false, true, [] { return false; }) == Gate::Direct &&
              gate_for_swapchain("", true, true, [] { return false; }) == Gate::Direct &&
              gate_for_swapchain("", true, false, [] { return false; }) == Gate::FrameGenStreamline,
          "a swapchain learned after the device hooks armed on demand is drawn on at Present; others keep their gate");
    {
        int a = 0, b = 0, c = 0;
        std::vector<ExecSeen> ran = {{&a, LIST_TYPE_DIRECT, 1, 1}, {&b, 2, 1, 2}};
        CHECK(seen_direct(ran, &a), "a held queue that executed as a direct queue is used");
        CHECK(!seen_direct(ran, &b) && !seen_direct(ran, &c) && !seen_direct(ran, nullptr),
              "a held pointer that is no direct queue the core saw is not used");
    }
    CHECK(!queue_safe_at_present(true, true), "a guessed queue on a Streamline swapchain is never drawn on at Present");
    CHECK(queue_safe_at_present(false, true) && queue_safe_at_present(true, false) && queue_safe_at_present(false, false),
          "a queue read from the swapchain or its creation, or guessed without Streamline, is drawn on");
    CHECK(std::string(fg_setting(hw).word()) == "off" && std::string(fg_setting("<frame_gen mode=\"2\" />").word()) == "on" &&
              std::string(fg_setting("").word()) == "unknown",
          "the start log words the game's frame generation setting");
}

// Models render::d3d12::exec_original: the hook sits on the native queue's ExecuteCommandLists (vtable
// slot 10) and its trampoline runs that body, which reads this as a native queue and each list as a
// native list. Streamline's queue proxy (vtable, refcount, native queue at +0x10) is what a swapchain
// created through Streamline's factory records as its queue; its device makes list proxies of the
// same shape, which its ExecuteCommandLists unwraps. Resources are never wrapped.
namespace dispatch {

constexpr size_t EXEC = 10;
constexpr uint32_t NATIVE = 0x51554555;

struct Native {
    const void *const *vt;
    uint32_t magic;
    unsigned executed;
};

struct Proxy {
    const void *const *vt;
    uint32_t refs;
    Native *base;
};

using ExecFn = void (*)(void *self, unsigned n, void *const *lists);

unsigned misread;

bool native(const void *object)
{
    uint32_t magic;
    memcpy(&magic, static_cast<const char *>(object) + offsetof(Native, magic), sizeof magic);
    return magic == NATIVE;
}

void native_exec(void *self, unsigned n, void *const *lists)
{
    for (unsigned i = 0; i < n; i++)
        if (!native(lists[i])) {
            misread++;
            return;
        }
    if (!native(self)) {
        misread++;
        return;
    }
    static_cast<Native *>(self)->executed += n;
}

void through_vtable(void *self, unsigned n, void *const *lists)
{
    reinterpret_cast<ExecFn>((*static_cast<const void *const *const *>(self))[EXEC])(self, n, lists);
}

const void *list_proxy_vt[EXEC + 1];

void proxy_exec(void *self, unsigned n, void *const *lists)
{
    std::vector<void *> unwrapped(lists, lists + n);
    for (auto &l : unwrapped)
        if (*static_cast<const void *const *const *>(l) == list_proxy_vt)
            l = static_cast<Proxy *>(l)->base;
    through_vtable(static_cast<Proxy *>(self)->base, n, unwrapped.data());
}

void other_hook(void *self, unsigned n, void *const *lists) { native_exec(self, n, lists); }

const void *hooked() { return reinterpret_cast<const void *>(&native_exec); }

void exec_original(void *q, unsigned n, void *const *lists)
{
    if (hud::arm_policy::vtable_slot_is(q, EXEC, hooked()))
        native_exec(q, n, lists);
    else
        through_vtable(q, n, lists);
}

}

static void test_original_dispatch()
{
    using namespace dispatch;
    const void *native_vt[EXEC + 1] = {}, *proxy_vt[EXEC + 1] = {}, *rehooked_vt[EXEC + 1] = {}, *list_vt[1] = {};
    native_vt[EXEC] = hooked();
    proxy_vt[EXEC] = reinterpret_cast<const void *>(&proxy_exec);
    rehooked_vt[EXEC] = reinterpret_cast<const void *>(&other_hook);
    Native game{native_vt, NATIVE, 0}, rehooked{rehooked_vt, NATIVE, 0};
    Proxy proxy{proxy_vt, 8, &game};
    Native list{list_vt, NATIVE, 0};
    Proxy list_proxy{list_proxy_vt, 1, &list};
    void *native_list[] = {&list}, *proxied_list[] = {&list_proxy}, *four[] = {&list, &list, &list, &list};

    CHECK(hud::arm_policy::vtable_slot_is(&game, EXEC, hooked()), "a native queue runs the hooked body");
    CHECK(!hud::arm_policy::vtable_slot_is(&proxy, EXEC, hooked()), "streamline's queue proxy does not");
    CHECK(!hud::arm_policy::vtable_slot_is(&rehooked, EXEC, hooked()), "a queue whose slot another hook moved does not");
    CHECK(!hud::arm_policy::vtable_slot_is(nullptr, EXEC, hooked()) && !hud::arm_policy::vtable_slot_is(&game, EXEC, nullptr),
          "no object or no hook is never the hooked body");

    misread = 0;
    native_exec(&proxy, 1, native_list);
    CHECK(misread == 1 && game.executed == 0,
          "the hooked body given the proxy reads the proxy as a queue (the crash at Present)");

    misread = 0;
    exec_original(&game, 1, native_list);
    exec_original(&proxy, 2, four);
    exec_original(&rehooked, 4, four);
    CHECK(misread == 0, "exec_original never hands the hooked body anything but a native queue");
    CHECK(game.executed == 3, "the proxy's lists reach the native queue behind it");
    CHECK(rehooked.executed == 4, "a queue hooked by someone else still runs, through its vtable");

    misread = 0;
    game.executed = 0;
    exec_original(&game, 1, proxied_list);
    CHECK(misread == 1 && game.executed == 0,
          "a list made on the queue proxy's device crashes the native queue, which passes the slot check");
    exec_original(&proxy, 1, proxied_list);
    CHECK(misread == 1 && game.executed == 1, "streamline's queue proxy unwraps its own list proxies");
    misread = 0;
    exec_original(&game, 1, native_list);
    exec_original(&proxy, 1, native_list);
    CHECK(misread == 0 && game.executed == 3,
          "a list made on the device of a game resource runs on the native queue and through the proxy");
}

static void test_png(const char *out)
{
    using namespace hud::png;
    uint32_t w = 97, h = 61;
    std::vector<uint8_t> px(size_t(w) * h * 4);
    for (uint32_t y = 0; y < h; y++)
        for (uint32_t x = 0; x < w; x++) {
            uint8_t *p = &px[(size_t(y) * w + x) * 4];
            p[0] = uint8_t(x * 2), p[1] = uint8_t(y * 4), p[2] = uint8_t((x / 8 + y / 8) % 2 ? 255 : 0), p[3] = 255;
        }
    std::vector<uint8_t> rgb;
    CHECK(to_rgb(Fmt::rgba8, px.data(), w * 4, w, h, rgb) && rgb.size() == size_t(w) * h * 3 && rgb[3] == 2 &&
              rgb[size_t(w) * 3 + 1] == 4,
          "rgba8 rows convert to rgb");
    std::vector<uint8_t> bgra(px);
    for (size_t i = 0; i < bgra.size(); i += 4)
        std::swap(bgra[i], bgra[i + 2]);
    std::vector<uint8_t> rgb2;
    CHECK(to_rgb(Fmt::bgra8, bgra.data(), w * 4, w, h, rgb2) && rgb2 == rgb, "bgra8 converts to the same rgb");
    uint32_t v = 1023u | (512u << 10) | (3u << 30);
    std::vector<uint8_t> one;
    CHECK(to_rgb(Fmt::rgb10a2, reinterpret_cast<uint8_t *>(&v), 4, 1, 1, one) && one[0] == 255 && one[1] == 128 && one[2] == 0,
          "r10g10b10a2 keeps the top 8 bits");
    uint16_t hf[4] = {0x3c00, 0x3800, 0x0000, 0x3c00};
    CHECK(to_rgb(Fmt::rgba16f, reinterpret_cast<uint8_t *>(hf), 8, 1, 1, one) && one[0] == 255 && one[1] == 188 && one[2] == 0,
          "scRGB half floats encode to sRGB");
    CHECK(fmt_of(24) == Fmt::rgb10a2 && fmt_of(10) == Fmt::rgba16f && fmt_of(28) == Fmt::rgba8 && fmt_of(87) == Fmt::bgra8 &&
              fmt_of(2) == Fmt::unknown,
          "swapchain formats map to converters");
    std::string png = encode_rgb(rgb.data(), w, h);
    CHECK(png.compare(0, 8, std::string("\x89PNG\r\n\x1a\n", 8)) == 0 && png.find("IHDR") == 12 &&
              png.find("IEND") != std::string::npos,
          "the capture writes a PNG signature, IHDR and IEND");
    if (!out)
        return;
    if (FILE *f = fopen(out, "wb")) {
        fwrite(png.data(), 1, png.size(), f);
        fclose(f);
    }
    if (FILE *f = fopen((std::string(out) + ".rgb").c_str(), "wb")) {
        fwrite(rgb.data(), 1, rgb.size(), f);
        fclose(f);
    }
}

static void test_device_hook_rival()
{
    using namespace hud::arm_policy;
    CHECK(device_hook_rival("RTSSHooks64.dll") == "RTSSHooks64.dll" &&
              device_hook_rival("C:\\Program Files (x86)\\RivaTuner Statistics Server\\rtsshooks64.DLL") == "RTSSHooks64.dll" &&
              device_hook_rival("RTSSHooks.dll") == "RTSSHooks.dll",
          "rivatuner's hook module is a device hook rival by name, path and case");
    CHECK(device_hook_rival("sl.interposer.dll").empty() && device_hook_rival("sl.dlss_g.dll").empty() &&
              device_hook_rival("medal-hook64-v2.dll").empty() && device_hook_rival("F1_25.exe").empty() &&
              device_hook_rival("").empty(),
          "streamline, other overlays and the game are not rivals");
    CHECK(device_hook_rival_in({"F1_25.exe", "sl.interposer.dll", "RTSSHooks64.dll", "dxgi.dll"}) == "RTSSHooks64.dll" &&
              device_hook_rival_in({"F1_25.exe", "sl.interposer.dll", "dxgi.dll"}).empty() && device_hook_rival_in({}).empty(),
          "a module list names its rival or none");
    CHECK(device_hooks_allowed("", -1) && device_hooks_allowed("", 1) && !device_hooks_allowed("RTSSHooks64.dll", -1) &&
              !device_hooks_allowed("RTSSHooks64.dll", 0) && device_hooks_allowed("RTSSHooks64.dll", 1),
          "a rival keeps the device hooks off unless SWOFTY_OVERLAY_FG / overlay_fg forces them");
    const ArmReasons none{}, menu{false, false, false, true}, overlay{true, false, false, false},
        overlay_menu{true, false, false, true}, capture_menu{false, true, false, true}, cover_menu{false, false, true, true};
    CHECK(!none.any() && menu.any() && overlay.any() && cover_menu.any(), "any reason asks for the present hook");
    CHECK(menu.menu_only() && !none.menu_only() && !overlay.menu_only() && !overlay_menu.menu_only() &&
              !capture_menu.menu_only() && !cover_menu.menu_only(),
          "the main menu alone is menu-only; an overlay addon, a capture or a cover is not");
    CHECK(!present_hook_yields(menu, "") && !present_hook_yields(overlay, "") && !present_hook_yields(overlay_menu, ""),
          "without a rival the present hook arms for every reason");
    CHECK(present_hook_yields(menu, "RTSSHooks64.dll") &&
              present_hook_yields(menu, "RTSSHooks64.dll (RivaTuner Statistics Server is running)"),
          "the main menu alone yields the present hook to rivatuner, by module or by its shared memory");
    const ArmReasons cover{false, false, true, false}, overlay_capture{true, true, false, false};
    CHECK(present_hook_yields(overlay, "RTSSHooks64.dll") && present_hook_yields(overlay_menu, "RTSSHooks64.dll") &&
              present_hook_yields(overlay, "RTSSHooks64.dll (RivaTuner Statistics Server is running)") &&
              present_hook_yields(cover, "RTSSHooks64.dll") && present_hook_yields(cover_menu, "RTSSHooks64.dll"),
          "an overlay addon or a cover yields the present hook to rivatuner too");
    CHECK(!present_hook_yields(capture_menu, "RTSSHooks64.dll") && !present_hook_yields(overlay_capture, "RTSSHooks64.dll"),
          "a frame capture still arms the present hook with rivatuner in the process");
    CHECK(present_hook_yields(overlay, "RTSSHooks64.dll", -1) && present_hook_yields(overlay, "RTSSHooks64.dll", 0) &&
              !present_hook_yields(overlay, "RTSSHooks64.dll", 1) && !present_hook_yields(menu, "RTSSHooks64.dll", 1) &&
              !present_hook_yields(overlay, "", 0),
          "SWOFTY_OVERLAY_RIVAL / overlay_rival arms the present hook with rivatuner in the process");
    CHECK(!present_hook_yields(none, "RTSSHooks64.dll"), "nothing to arm yields nothing");
}

static void test_fg_gate()
{
    using hud::arm_policy::Gate;
    CHECK(hud::arm_policy::gate_for(false, false, true) == Gate::Direct, "no frame generation module draws at Present");
    CHECK(hud::arm_policy::gate_for(false, true, true) == Gate::Direct, "streamline with frame generation off draws at Present");
    CHECK(hud::arm_policy::gate_for(false, true, false) == Gate::FrameGenStreamline,
          "streamline with frame generation on is gated");
    CHECK(hud::arm_policy::gate_for(true, false, true) == Gate::FrameGenNamed, "a named frame generation module is gated");
    CHECK(hud::arm_policy::gate_for(true, true, true) == Gate::FrameGenNamed, "a named module wins over streamline");
    // FidelityFX's loader creates the swapchain for upscaling too: it gates like Streamline, not like a named module
    CHECK(hud::arm_policy::ffx_loader("amd_fidelityfx_dx12.dll") &&
              hud::arm_policy::ffx_loader("C:\\Games\\F1 25\\AMD_FidelityFX_DX12.dll") &&
              hud::arm_policy::ffx_loader("amd_fidelityfx_dx12.dll (calls Present)"),
          "the fidelityfx loader is recognised by name, path and as a Present caller");
    CHECK(!hud::arm_policy::ffx_loader("amd_fidelityfx_framegeneration_dx12.dll") &&
              !hud::arm_policy::ffx_loader("ffx_frameinterpolation_x64.dll") && !hud::arm_policy::ffx_loader("") &&
              !hud::arm_policy::ffx_loader("sl.dlss_g.dll"),
          "frame generation modules and other names are not the loader");
    {
        auto gate = [](const char *fg, bool streamline, bool fg_off) {
            return hud::arm_policy::gate_for_swapchain(fg, streamline, [=] { return fg_off; });
        };
        CHECK(gate("", false, true) == Gate::Direct && gate("", true, false) == Gate::FrameGenStreamline &&
                  gate("libxess_fg.dll", false, true) == Gate::FrameGenNamed,
              "gate_for_swapchain keeps the plain, streamline and named cases");
        {
            bool asked = false;
            hud::arm_policy::gate_for_swapchain("ffx_frameinterpolation_x64.dll", false, [&] { return asked = true; });
            hud::arm_policy::gate_for_swapchain("", false, [&] { return asked = true; });
            CHECK(!asked, "the settings are not read when they cannot change the gate");
        }
        CHECK(gate("amd_fidelityfx_dx12.dll", false, true) == Gate::Direct,
              "the fidelityfx loader with frame generation off draws at Present");
        CHECK(gate("amd_fidelityfx_dx12.dll", true, true) == Gate::Direct,
              "the fidelityfx loader over streamline's interposer with frame generation off draws at Present");
        CHECK(gate("amd_fidelityfx_dx12.dll", false, false) == Gate::FrameGenStreamline,
              "the fidelityfx loader with frame generation on is gated");
        CHECK(gate("amd_fidelityfx_framegeneration_dx12.dll", false, true) == Gate::FrameGenNamed,
              "a fidelityfx frame generation provider stays a named module");
        CHECK(hud::arm_policy::arm_on_fg_swapchain("amd_fidelityfx_framegeneration_dx12.dll", -1) &&
                  hud::arm_policy::arm_on_fg_swapchain("libxess_fg.dll", -1) &&
                  hud::arm_policy::arm_on_fg_swapchain("a non-direct present queue", 1),
              "named FG swapchains arm device hooks on creation even when hardware settings had frame_gen=0");
        CHECK(!hud::arm_policy::arm_on_fg_swapchain("amd_fidelityfx_framegeneration_dx12.dll", 0) &&
                  !hud::arm_policy::arm_on_fg_swapchain("amd_fidelityfx_dx12.dll", -1) &&
                  !hud::arm_policy::arm_on_fg_swapchain("", -1),
              "explicit overlay_fg=0, the passthrough FFX loader, and plain swapchains do not arm on creation");
    }
    CHECK(hud::arm_policy::draws_at_present(Gate::Direct) && !hud::arm_policy::draws_at_present(Gate::FrameGenNamed) &&
              !hud::arm_policy::draws_at_present(Gate::FrameGenStreamline),
          "Present renders only for the direct gate");
    CHECK(hud::arm_policy::draws_before_present(Gate::FrameGenNamed, true) &&
              hud::arm_policy::draws_before_present(Gate::FrameGenStreamline, true),
          "gated swapchains draw before Present when the device hooks armed");
    CHECK(!hud::arm_policy::draws_before_present(Gate::FrameGenNamed, false) &&
              !hud::arm_policy::draws_before_present(Gate::Direct, true),
          "no device hooks or no gate means no exec-time draw");
    for (int g = 0; g < 3; g++) {
        auto gate = Gate(g);
        CHECK(hud::arm_policy::draws_at_present(gate) != hud::arm_policy::draws_before_present(gate, true),
              "a frame is drawn at Present or before it, never both");
    }
}

static void test_fg_barriers()
{
    using namespace hud::arm_policy;
    CHECK(presents_back_buffer(STATE_RENDER_TARGET, STATE_PRESENT, 0), "render target to present/common counts");
    CHECK(presents_back_buffer(STATE_RENDER_TARGET, STATE_PRESENT, 0x2), "an end-only split barrier counts");
    CHECK(!presents_back_buffer(STATE_RENDER_TARGET, STATE_PRESENT, BARRIER_FLAG_BEGIN_ONLY), "a begin-only split does not");
    CHECK(!presents_back_buffer(STATE_PRESENT, STATE_RENDER_TARGET, 0), "present to render target does not");
    CHECK(!presents_back_buffer(STATE_RENDER_TARGET, 0x80, 0), "render target to a shader read does not");
    CHECK(!presents_back_buffer(0x8, STATE_PRESENT, 0), "unordered access to present does not");
    CHECK(state_after_draw(STATE_PRESENT) == STATE_PRESENT, "the overlay leaves the buffer in the state the game left it");
    CHECK(renderable_format(27) == 28 && renderable_format(90) == 87 && renderable_format(23) == 24 && renderable_format(9) == 10,
          "typeless back buffer formats get their typed view");
    CHECK(renderable_format(24) == 24 && renderable_format(10) == 10 && renderable_format(87) == 87,
          "typed formats stay as they are");
    CHECK(output_for(renderable_format(23), 12, -1) == HDR10_PQ &&
              output_for(renderable_format(9), COLOR_SPACE_UNSET, -1) == SCRGB,
          "output mode follows the typed format and the recorded colour space");
    CHECK(pending_fresh(1000, 1000) && pending_fresh(1250, 1000) && !pending_fresh(1251, 1000) && !pending_fresh(900, 1000),
          "a pending frame is used for a quarter of a second");
    CHECK(pending_covers(true, 1000, 1000) && pending_covers(true, 1039, 1000) && !pending_covers(true, 1040, 1000) &&
              !pending_covers(false, 1000, 1000) && !pending_covers(true, 900, 1000),
          "a frame still waiting for the game's present barrier stands in for the next present's, for a game frame at most");
    CHECK(target_fits(1920, 1080, 1920, 1080) && !target_fits(1920, 1080, 1280, 720) && !target_fits(0, 0, 0, 0),
          "the frame is drawn only into a buffer of its own size");
}

struct FakeQueue {};
struct FakeList {};

static void test_exec_plan()
{
    using Plan = render::d3d12::BasicExecPlan<FakeQueue>;
    FakeQueue q;
    FakeList l[5];
    FakeList *const lists[] = {&l[0], &l[1], &l[2], &l[3], &l[4]};
    std::string log;
    auto run = [&](FakeQueue *, unsigned count, FakeList *const *first) {
        log += "[";
        for (unsigned i = 0; i < count; i++)
            log += char('0' + (first[i] - &l[0]));
        log += "]";
    };
    auto mark = [&](const char *name) { return [&log, name](FakeQueue *) { log += name; }; };

    Plan none;
    run_plan(none, &q, 5u, lists, run);
    CHECK(log == "[01234]" && none.steps.capacity() == 0, "no steps: one submission of every list, nothing allocated");

    log.clear();
    Plan split;
    split.after(2, mark("a"));
    run_plan(split, &q, 5u, lists, run);
    CHECK(log == "[012]a[34]", "a step after list 2 splits the batch there");

    log.clear();
    Plan same;
    same.after(1, mark("a"));
    same.at_end(mark("e"));
    same.after(1, mark("b"));
    same.after(0, mark("z"));
    run_plan(same, &q, 5u, lists, run);
    CHECK(log == "[0]z[1]ab[234]e", "steps after one list run in subscription order, in list order, at_end last");

    log.clear();
    Plan last;
    last.after(4, mark("a"));
    last.at_end(mark("e"));
    run_plan(last, &q, 5u, lists, run);
    CHECK(log == "[01234]ae", "a step after the last list and the end steps share one submission");

    log.clear();
    Plan end_only;
    end_only.at_end(mark("e"));
    run_plan(end_only, &q, 3u, lists, run);
    CHECK(log == "[012]e", "an end step runs after every list");

    log.clear();
    Plan beyond;
    beyond.after(9, mark("a"));
    run_plan(beyond, &q, 3u, lists, run);
    CHECK(log == "[012]a", "an index past the batch means its end");

    log.clear();
    Plan first;
    first.after(0, mark("a"));
    first.after(0, mark("b"));
    run_plan(first, &q, 1u, lists, run);
    CHECK(log == "[0]ab", "a one-list batch with two steps");

    log.clear();
    Plan empty_batch;
    empty_batch.at_end(mark("e"));
    run_plan(empty_batch, &q, 0u, lists, run);
    CHECK(log == "e", "an empty batch still runs its end steps");
}

static void test_text_entry()
{
    using namespace hud::input;
    CHECK(hud::text_entry::is_entry_message("team_name_entry") && hud::text_entry::is_entry_message("Profile_Name_Entry"),
          "a name entry popup counts as a text box");
    CHECK(!hud::text_entry::is_entry_message("rnd_research_complete") &&
              !hud::text_entry::is_entry_message("career_entrylist_popup") &&
              hud::text_entry::is_entry_message("driver_search") && hud::text_entry::is_entry_message("lobby_text_input"),
          "text entry names match whole words between underscores, not inside other words");
    CHECK(!hud::text_entry::is_entry_message("beta_motd") && !hud::text_entry::is_entry_message("swofty_message"),
          "an ordinary popup is not a text box");
    hud::text_entry::State st;
    CHECK(!st.active(1000), "no text box is open at start");
    st.begin(1000);
    CHECK(st.active(1001) && st.active(1000 + hud::text_entry::IDLE_MS - 1), "a text box is open from its popup");
    CHECK(!st.active(1000 + hud::text_entry::IDLE_MS), "an abandoned text box times out");
    st.begin(1000);
    st.key('B', 15000);
    CHECK(st.active(30000), "typing keeps the text box open");
    st.key(hud::text_entry::KEY_ENTER, 31000);
    CHECK(!st.active(31001), "enter closes the text box");
    st.begin(40000);
    st.key(hud::text_entry::KEY_ESCAPE, 40010);
    CHECK(!st.active(40011), "escape closes the text box");
    st.key('B', 50000);
    CHECK(!st.active(50001), "a key outside a text box does not open one");
    st.begin(60000);
    CHECK(st.first_suppression() && !st.first_suppression(), "a suppression is logged once per text box");
    st.begin(61000);
    CHECK(st.first_suppression(), "the next text box logs again");

    Snapshot s;
    fold(s, {{Ev::key_down, 'B', 0, 0}}, 1, 1);
    Focus f;
    SwoftyInput out{};
    out.size = sizeof out;
    view(s, f, "addon", out, true);
    CHECK(!bit(out.keys_down, 'B') && !bit(out.keys_pressed, 'B') && !bit(out.keys_typed, 'B'),
          "addons see no keys while a text box has focus");
    out.size = sizeof out;
    view(s, f, "addon", out, false);
    CHECK(bit(out.keys_pressed, 'B'), "addons see keys when no text box has focus");
}

static void test_key_log()
{
    hud::input::KeyLog log;
    CHECK(!log.take(), "the Showroom key log is off until the Showroom opens");
    CHECK(log.open() && !log.open(), "opening arms it once; routes fired while it is open do not re-arm it");
    int taken = 0;
    for (int i = 0; i < 100; i++)
        taken += log.take();
    CHECK(taken == hud::input::KEY_LOG_LINES, "at most 20 messages are logged per open");
    log.opened = false;
    CHECK(log.open() && log.take(), "a later open logs again");
}

int main(int argc, char **argv)
{
    test_font();
    test_measure();
    test_culling();
    test_v1_geometry();
    test_v2_geometry();
    test_text_effects();
    test_batches();
    test_transforms();
    test_layout_helpers();
    test_nine_slice();
    test_cap();
    test_text_cache();
    test_input();
    test_joy();
    test_text_entry();
    test_registry();
    test_build_dispatch();
    test_image_registry();
    test_image_decode();
    test_guard();
    test_original_dispatch();
    test_device_hook_rival();
    test_fg_gate();
    test_fg_barriers();
    test_exec_plan();
    test_key_log();
    test_png(argc > 1 ? argv[1] : nullptr);
    test_scene(argc > 2 ? argv[2] : nullptr);
    if (failures)
        printf("\n%d check(s) FAILED\n", failures);
    else
        printf("\nall hud draw-list checks passed\n");
    return failures ? 1 : 0;
}
