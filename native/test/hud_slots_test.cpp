// The hud.slot reader (src/core/hud/slots_logic.hpp) over a fake heap, and the placement math of
// swofty/hud_slot.hpp. Run by native/test/run_hud_slots_test.sh.
#include "core/hud/slots_logic.hpp"

#include <swofty/hud_slot.hpp>

#include <cmath>
#include <cstdio>
#include <cstring>
#include <vector>

namespace s = hud::slots;
namespace hs = swofty::hud_slot;

int failures = 0;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

bool near(float a, float b) { return std::fabs(a - b) < 0.01f; }

struct Heap {
    std::vector<uint8_t> bytes = std::vector<uint8_t>(0x10000);
    static constexpr uintptr_t BASE = 0x10000;
    bool readable(uintptr_t a, size_t n) const { return a >= BASE && a + n <= BASE + bytes.size(); }
    uintptr_t translate(uintptr_t a) const { return reinterpret_cast<uintptr_t>(bytes.data()) + (a - BASE); }
    template <class T> void put(uintptr_t a, T v) { std::memcpy(bytes.data() + (a - BASE), &v, sizeof v); }
};

constexpr uintptr_t DATA = 0x11000, ENTRIES = 0x14000, LISTEN = 0x15000, CTRL = 0x15100, LAYOUTS = 0x15400, LAYOUT = 0x15500,
                    KEYS = 0x15600, BOXES = 0x15800, BOX = 0x15900;

void entry(Heap &h, int i, uint32_t key, float x, float y, bool on, float scale)
{
    uintptr_t at = ENTRIES + uintptr_t(i) * s::ENTRY;
    h.put(at, key);
    h.put(at + 4, key);
    h.put(at + s::E_X, x);
    h.put(at + s::E_Y, y);
    h.put<uint8_t>(at + s::E_ENABLED, on);
    h.put(at + s::E_OPACITY, 1.0f);
    h.put(at + s::E_SCALE, scale);
}

void test_keys()
{
    CHECK(s::djb2("racedial_f1") == 647083312u);
    CHECK(s::djb2("qualifyingminimap") == 1516591561u);
    CHECK(s::key("acme.radio", "Card-1") == "swofty_acme_radio_card_1");
}

void test_reader()
{
    Heap h;
    std::string k = s::key("acme.radio", "card");
    uint32_t race = s::djb2("race" + k), quali = s::djb2("qualifying" + k);
    const int cap = 8;
    h.put(DATA + s::MAP + s::MAP_ENTRIES, ENTRIES);
    uintptr_t info = ENTRIES + cap * s::ENTRY;
    h.put(DATA + s::MAP + s::MAP_INFO, info);
    entry(h, 2, quali, -1.0f, 2.0f, true, 1.5f);
    h.put<uint8_t>(info + 2, 1);
    entry(h, 5, race, 3.0f, -1.0f, false, 0.75f);
    h.put<uint8_t>(info + 5, 1);
    entry(h, 6, 1234, 0, 0, true, 1);
    s::Reader<Heap> r{h};
    s::Entry e = r.entry(DATA, race);
    CHECK(e.found && near(e.x, 3) && near(e.y, -1) && !e.enabled && near(e.scale, 0.75f));
    CHECK(!r.entry(DATA, 1234).found);
    CHECK(!r.entry(DATA, 99).found);

    h.put(DATA + s::LISTENERS, LISTEN);
    h.put(DATA + s::LISTENERS_END, LISTEN + 2 * s::LISTENER);
    h.put(LISTEN + 8, uintptr_t(0x15200));
    h.put(LISTEN + s::LISTENER + 8, CTRL);
    CHECK(r.editor(DATA) == 0);
    h.put<uint8_t>(CTRL + s::C_EDITOR, 1);
    CHECK(r.editor(DATA) == CTRL);
    CHECK(r.any_controller(DATA) == CTRL);

    h.put(DATA + s::LAYOUT_LIST, LAYOUTS);
    h.put(DATA + s::LAYOUT_LIST_END, LAYOUTS + 16);
    h.put(LAYOUTS + 8, LAYOUT);
    h.put<int32_t>(CTRL + s::C_LAYOUT, 1);
    h.put<uint32_t>(LAYOUT + s::L_COUNT, 2);
    h.put(LAYOUT + s::L_KEYS, KEYS);
    h.put<uint32_t>(KEYS, 7);
    h.put<uint32_t>(KEYS + 4, quali);
    CHECK(r.layout_has(DATA, CTRL, quali));
    CHECK(!r.layout_has(DATA, CTRL, race));
    h.put<int32_t>(CTRL + s::C_LAYOUT, 5);
    CHECK(!r.layout_has(DATA, CTRL, quali));

    h.put(CTRL + s::C_BOXES, BOXES);
    h.put(CTRL + s::C_BOXES_INFO, BOXES + 4 * 8);
    h.put(BOXES + 3 * 8, BOX);
    h.put<uint8_t>(BOXES + 4 * 8 + 3, 1);
    h.put(BOX, quali);
    h.put(BOX + s::B_MIN, -2.0f);
    h.put(BOX + s::B_MIN + 4, 1.0f);
    h.put(BOX + s::B_MAX, 1.0f);
    h.put(BOX + s::B_MAX + 4, 3.0f);
    CHECK(!r.box(CTRL, quali).valid);
    h.put<uint8_t>(BOX + s::B_VALID, 1);
    s::Box b = r.box(CTRL, quali);
    CHECK(b.valid && near(b.x0, -2) && near(b.y1, 3));

    h.put(DATA + s::MAP + s::MAP_INFO, ENTRIES + 3);
    CHECK(!r.entry(DATA, race).found);
}

void test_linked()
{
    Heap h;
    constexpr uintptr_t TABLE = 0x16000, LIST = 0x16800;
    const uintptr_t info = TABLE + 4 * s::LINKED_ENTRY;
    const uint32_t group = s::djb2("practicefavourite_goals"), boosts = s::djb2("practicepractice_notifications");
    s::Reader<Heap> r{h};
    CHECK(r.linked(DATA).empty());
    h.put(DATA + s::LINKED + s::MAP_ENTRIES, TABLE);
    h.put(DATA + s::LINKED + s::MAP_INFO, info);
    uintptr_t at = TABLE + 2 * s::LINKED_ENTRY;
    h.put(at, group);
    h.put(at + s::LINKED_KEYS, LIST);
    h.put(at + s::LINKED_KEYS_END, LIST + 8);
    h.put(LIST, boosts);
    h.put(LIST + 4, group);
    CHECK(r.linked(DATA).empty());
    h.put<uint8_t>(info + 2, 1);
    auto t = r.linked(DATA);
    CHECK(t.size() == 1 && t[group] == std::vector<uint32_t>{boosts});
    h.put(at + s::LINKED_KEYS_END, LIST + 4 * (s::MAX_LINKED + 1));
    CHECK(r.linked(DATA).empty());
    h.put(at + s::LINKED_KEYS_END, uintptr_t(0x90000));
    CHECK(r.linked(DATA).empty());
    h.put(DATA + s::LINKED + s::MAP_INFO, info + 1);
    CHECK(r.linked(DATA).empty());
}

void test_pick()
{
    Heap h;
    std::string k = s::key("acme.radio", "card");
    uint32_t race = s::djb2("race" + k), quali = s::djb2("qualifying" + k), prac = s::djb2("practice" + k);
    const int cap = 8;
    h.put(DATA + s::MAP + s::MAP_ENTRIES, ENTRIES);
    uintptr_t info = ENTRIES + cap * s::ENTRY;
    h.put(DATA + s::MAP + s::MAP_INFO, info);
    h.put(DATA + s::LISTENERS, LISTEN);
    h.put(DATA + s::LISTENERS_END, LISTEN + s::LISTENER);
    h.put(LISTEN + 8, CTRL);
    h.put(DATA + s::LAYOUT_LIST, LAYOUTS);
    h.put(DATA + s::LAYOUT_LIST_END, LAYOUTS + 8);
    h.put(LAYOUTS, LAYOUT);
    h.put<int32_t>(CTRL + s::C_LAYOUT, 0);
    h.put<uint32_t>(LAYOUT + s::L_COUNT, 1);
    h.put(LAYOUT + s::L_KEYS, KEYS);
    h.put<uint32_t>(KEYS, quali);
    s::Reader<Heap> r{h};
    const s::Default def{true, 1.0f, 0.63f};
    auto put = [&](int i, uint32_t key, float x, float y, bool on, float scale) {
        entry(h, i, key, x, y, on, scale);
        h.put<uint8_t>(info + i, 1);
    };

    s::Pick p = s::pick(r, DATA, CTRL, k, def, false);
    CHECK(p.key == 0 && !p.fell_back);

    put(1, race, 3.0f, 1.0f, true, 1);
    p = s::pick(r, DATA, CTRL, k, def, false);
    CHECK(p.key == race && p.fell_back && std::string(p.layout) == "race" && std::string(p.current) == "qualifying");
    p = s::pick(r, DATA, CTRL, k, def, true);
    CHECK(p.key == 0 && !p.fell_back);

    put(2, prac, 5.0f, 1.0f, true, 1);
    p = s::pick(r, DATA, CTRL, k, def, false);
    CHECK(p.key == race && p.fell_back);

    put(3, quali, -1.0f, 2.0f, true, 1);
    p = s::pick(r, DATA, CTRL, k, def, false);
    CHECK(p.key == quali && !p.fell_back && std::string(p.layout) == "qualifying");
    p = s::pick(r, DATA, CTRL, k, def, true);
    CHECK(p.key == quali);

    p = s::pick(r, DATA, 0, k, def, false);
    CHECK(p.key == race && !p.fell_back && p.current == nullptr);

    h.put<uint32_t>(KEYS, 7);
    p = s::pick(r, DATA, CTRL, k, def, true);
    CHECK(p.absent && p.key == 0 && p.current == nullptr);
    p = s::pick(r, DATA, CTRL, k, def, false);
    CHECK(!p.absent && p.key == race);
    h.put<int32_t>(CTRL + s::C_LAYOUT, 3);
    p = s::pick(r, DATA, CTRL, k, def, true);
    CHECK(!p.absent && p.key == race);
}

void test_pick_defaults()
{
    Heap h;
    std::string k = s::key("acme.radio", "card");
    uint32_t race = s::djb2("race" + k), quali = s::djb2("qualifying" + k), prac = s::djb2("practice" + k);
    const int cap = 8;
    h.put(DATA + s::MAP + s::MAP_ENTRIES, ENTRIES);
    uintptr_t info = ENTRIES + cap * s::ENTRY;
    h.put(DATA + s::MAP + s::MAP_INFO, info);
    h.put(DATA + s::LISTENERS, LISTEN);
    h.put(DATA + s::LISTENERS_END, LISTEN + s::LISTENER);
    h.put(LISTEN + 8, CTRL);
    h.put(DATA + s::LAYOUT_LIST, LAYOUTS);
    h.put(DATA + s::LAYOUT_LIST_END, LAYOUTS + 8);
    h.put(LAYOUTS, LAYOUT);
    h.put<int32_t>(CTRL + s::C_LAYOUT, 0);
    h.put<uint32_t>(LAYOUT + s::L_COUNT, 1);
    h.put(LAYOUT + s::L_KEYS, KEYS);
    h.put<uint32_t>(KEYS, quali);
    s::Reader<Heap> r{h};
    const s::Default def{true, 0.0f, 0.63f};
    const s::Default unknown;
    auto put = [&](int i, uint32_t key, float x, float y, bool on, float scale) {
        entry(h, i, key, x, y, on, scale);
        h.put<uint8_t>(info + i, 1);
    };

    put(0, quali, 0.0f, 0.63f, true, 1.0f);
    put(1, prac, 0.002f, 0.632f, true, 1.0f);
    s::Pick p = s::pick(r, DATA, CTRL, k, def, false);
    CHECK(p.key == quali && !p.fell_back);

    put(2, race, 0.0f, 1.74f, true, 1.09f);
    p = s::pick(r, DATA, CTRL, k, def, false);
    CHECK(p.key == race && p.fell_back && std::string(p.layout) == "race");
    p = s::pick(r, DATA, CTRL, k, def, true);
    CHECK(p.key == quali && !p.fell_back);
    p = s::pick(r, DATA, CTRL, k, unknown, false);
    CHECK(p.key == quali && !p.fell_back);

    put(2, race, 0.0f, 0.63f, true, 1.0f);
    put(1, prac, 0.0f, 0.63f, true, 1.04f);
    p = s::pick(r, DATA, CTRL, k, def, false);
    CHECK(p.key == prac && p.fell_back);

    put(1, prac, 0.0f, 0.63f, true, 1.0f);
    put(2, race, 0.0f, 0.63f, false, 1.0f);
    p = s::pick(r, DATA, CTRL, k, def, false);
    CHECK(p.key == race && p.fell_back);

    put(0, quali, 0.0f, 0.63f, false, 1.0f);
    p = s::pick(r, DATA, CTRL, k, def, false);
    CHECK(p.key == quali && !p.fell_back);

    put(0, quali, 0.0f, 0.63f, true, 1.0f);
    put(2, race, 0.0f, 0.63f, true, 1.0f);
    p = s::pick(r, DATA, CTRL, k, def, false);
    CHECK(p.key == quali && !p.fell_back);
}

void test_place()
{
    hs::Slot slot{"card", "Card", 0.02f, 0.55f, 0.28f, 0.12f, hs::Anchor::left};
    SwoftyHudSlotState st{};
    st.size = sizeof st;
    hs::Placement p = hs::place(slot, st, 1920, 1080);
    CHECK(near(p.x, 0.02f * 1920) && near(p.y, 0.55f * 1080) && near(p.w, 0.28f * 1920) && near(p.h, 0.12f * 1080));
    CHECK(p.visible && !p.live);
    float ux, uy;
    hs::default_offset(slot, ux, uy);
    st.found = 1;
    st.enabled = 1;
    st.x = ux + 1.0f;
    st.y = uy - 0.5f;
    st.scale = 2;
    st.opacity = 1;
    p = hs::place(slot, st, 1920, 1080);
    float cx = (0.02f + 0.14f) * 1920 + 100, cy = (0.55f + 0.06f) * 1080 + 50;
    CHECK(near(p.w, 0.56f * 1920) && near(p.h, 0.24f * 1080));
    CHECK(near(p.x + p.w / 2, cx) && near(p.y + p.h / 2, cy));
    p = hs::place(slot, st, 960, 540);
    CHECK(near(p.x + p.w / 2, cx / 2));
    st.has_box = 1;
    st.box[0] = -9.6f;
    st.box[1] = 4.4f;
    st.box[2] = -8.6f;
    st.box[3] = 5.4f;
    p = hs::place(slot, st, 1920, 1080);
    CHECK(near(p.x, 0) && near(p.y, 0) && near(p.w, 100) && near(p.h, 100));
    st.enabled = 0;
    CHECK(!hs::place(slot, st, 1920, 1080).visible);
}

void test_hidden_in_editor()
{
    s::Entry e;
    e.found = true;
    e.x = 2;
    CHECK(!s::shown_in_editor(e, true, true).enabled);
    CHECK(s::shown_in_editor(e, true, true).found && near(s::shown_in_editor(e, true, true).x, 2));
    CHECK(s::shown_in_editor(e, true, false).enabled);
    CHECK(s::shown_in_editor(e, false, true).enabled);
    e.enabled = false;
    CHECK(!s::shown_in_editor(e, false, false).enabled);
}

bool at(const hs::Placement &p, float x, float y, float w, float h)
{
    return std::fabs(p.x - x) < 1.5f && std::fabs(p.y - y) < 1.5f && std::fabs(p.w - w) < 1.5f && std::fabs(p.h - h) < 1.5f;
}

void test_place_ultrawide()
{
    struct Case {
        hs::Slot slot;
        float x, y, w, h;
    };
    const Case defaults[] = {
        {{"tower", "", 0.0422f, 0.0361f, 0.1297f, 0.9269f, hs::Anchor::top_left}, 108, 51, 332, 1334},
        {{"race_control", "", 0.2f, 0.03f, 0.6f, 0.07f, hs::Anchor::top}, 1792, 43, 1536, 100},
        {{"pit_stop", "", 0.8245f, 0.837f, 0.1281f, 0.1222f, hs::Anchor::bottom_right}, 4670, 1205, 327, 175},
    };
    SwoftyHudSlotState st{};
    st.size = sizeof st;
    for (const Case &c : defaults)
        CHECK(at(hs::place(c.slot, st, 5120, 1440), c.x, c.y, c.w, c.h));

    hs::Slot radio{"team_radio", "", 0.812f, 0.4296f, 0.1411f, 0.2509f, hs::Anchor::right};
    st.found = 1;
    st.enabled = 1;
    st.scale = 1;
    st.opacity = 1;
    st.x = -1.369f;
    st.y = 0.123f;
    hs::Placement placed = hs::place(radio, st, 5120, 1440);
    CHECK(at(placed, 4757, 523, 361, 361));
    st.scale = 2;
    CHECK(at(hs::place(radio, st, 5120, 1440), placed.x - placed.w / 2, placed.y - placed.h / 2, placed.w * 2, placed.h * 2));

    hs::Slot map{"track_map", "", 0.7333f, 0.05f, 0.2467f, 0.2467f, hs::Anchor::top_right};
    st.scale = 1;
    st.x = -2.756f;
    st.y = -1.8635f;
    CHECK(at(hs::place(map, st, 5120, 1440), 4437, 71, 631, 355));
    st.has_box = 1;
    st.box[0] = 7.039f;
    st.box[1] = 2.205f;
    st.box[2] = 9.405f;
    st.box[3] = 4.868f;
    CHECK(at(hs::place(map, st, 5120, 1440), 4437, 71, 631, 355));
}

hs::Placement stretched(const hs::Slot &s, const SwoftyHudSlotState &st, float fb_w, float fb_h)
{
    hs::Placement p;
    float ux, uy, scale = 1;
    hs::default_offset(s, ux, uy);
    if (st.found) {
        ux = st.x;
        uy = st.y;
        scale = st.scale > 0 ? st.scale : 1;
    }
    float fx, fy;
    hs::anchor_fraction(s.anchor, fx, fy);
    float cx = fx * hs::kUnitsW - hs::kUnitsW / 2 + ux;
    float cy = hs::kUnitsH / 2 - fy * hs::kUnitsH + uy;
    float hw = s.w * hs::kUnitsW / 2 * scale, hh = s.h * hs::kUnitsH / 2 * scale;
    float x0 = cx - hw, x1 = cx + hw, y0 = cy - hh, y1 = cy + hh;
    if (st.found && st.has_box && st.box[2] > st.box[0] && st.box[3] > st.box[1]) {
        x0 = st.box[0];
        y0 = st.box[1];
        x1 = st.box[2];
        y1 = st.box[3];
    }
    float sx = fb_w / hs::kUnitsW, sy = fb_h / hs::kUnitsH;
    p.x = (x0 + hs::kUnitsW / 2) * sx;
    p.y = (hs::kUnitsH / 2 - y1) * sy;
    p.w = (x1 - x0) * sx;
    p.h = (y1 - y0) * sy;
    return p;
}

void test_place_narrow()
{
    const float screens[][2] = {{1920, 1080}, {2560, 1440}, {1280, 800}, {1440, 1080}, {1080, 1920}};
    for (const auto &fb : screens)
        for (int a = 0; a < 9; a++)
            for (int found = 0; found < 2; found++)
                for (int has_box = 0; has_box < 2; has_box++) {
                    hs::Slot slot{"s", "", 0.7333f, 0.05f, 0.2467f, 0.2467f, hs::Anchor(a)};
                    SwoftyHudSlotState st{};
                    st.size = sizeof st;
                    st.found = found;
                    st.enabled = 1;
                    st.scale = 1.37f;
                    st.x = 1.3f;
                    st.y = -0.7f;
                    st.has_box = has_box;
                    st.box[0] = -2;
                    st.box[1] = -1;
                    st.box[2] = 1;
                    st.box[3] = 2;
                    hs::Placement p = hs::place(slot, st, fb[0], fb[1]), q = stretched(slot, st, fb[0], fb[1]);
                    CHECK(near(p.x, q.x) && near(p.y, q.y) && near(p.w, q.w) && near(p.h, q.h));
                }
}

int main()
{
    test_keys();
    test_hidden_in_editor();
    test_reader();
    test_linked();
    test_pick();
    test_pick_defaults();
    test_place();
    test_place_ultrawide();
    test_place_narrow();
    if (failures) {
        std::printf("hud_slots_test: %d failure(s)\n", failures);
        return 1;
    }
    std::printf("hud_slots_test: ok\n");
    return 0;
}
