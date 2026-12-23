#include "core/frontend/keybind_editor.hpp"
#ifdef _WIN32
#include "core/hud/overlay/input.hpp"
#endif

#include <cassert>
#include <cstdio>

namespace kb = frontend::keybind;
using swofty::keybind::Binding;

struct Row {
    std::string id, label;
    int current;
    std::string type = "keybind";
    std::vector<std::string> values{"none", "mouse.x1", "key.49", "wheel.down", "pad.a", "pad.rt"};
    std::vector<std::string> texts{"Off", "Mouse 4", "1", "Wheel down", "Pad A", "Pad RT"};
    std::vector<std::string> commands{"clear", "side", "digit", "wheel", "a", "rt"};
};

int main()
{
#ifdef _WIN32
    RAWINPUT raw{};
    raw.header.dwType = RIM_TYPEKEYBOARD;
    raw.data.keyboard.VKey = VK_RETURN;
    assert(!hud::overlay::binding_release(raw));
    raw.data.keyboard.Flags = RI_KEY_BREAK | RI_KEY_E0;
    assert(hud::overlay::binding_release(raw));
    raw.header.dwType = RIM_TYPEMOUSE;
    assert(!hud::overlay::binding_release(raw));
#endif
    kb::Editor editor;
    {
        kb::Capture capture;
        auto token = capture.begin(1000);
        // The game must still get Esc if there is no renderer or it stops drawing.
        assert(capture.listening(1000) && !capture.holding(1000));
        assert(!capture.holding(3000));
        capture.sample({}, true, 3100);
        assert(capture.holding(3101));
        assert(!capture.holding(3500) && capture.listening(3500));
        capture.sample({}, true, 3600);
        assert(capture.holding(3601));
        capture.cancel(token);
        assert(!capture.holding(3602));
        capture.begin(4000);
        assert(!capture.holding(4000));
        capture.sample({}, true, 13999);
        assert(capture.holding(13999) && !capture.holding(14000));
    }
    std::vector<Row> rows{{"up", "Shift up", 1}, {"down", "Shift down", 2}};
    std::string last;
    auto commit = [&](const std::string &command) { last = command; };
    auto begin = [&] {
        last.clear();
        editor.clear();
        editor.select(rows, 0, 0, 1000);
        hud::input::Snapshot first;
        first.pressed = SWOFTY_MOUSE_LEFT;
        first.pad_buttons = SWOFTY_PAD_A;
        kb::capture().sample(first, true, 1000);
        assert(!editor.poll(rows, 1000, commit));
    };
    begin();
    hud::input::Snapshot in;
    in.pad_buttons = SWOFTY_PAD_A;
    kb::capture().sample(in, true, 1300);
    assert(!editor.poll(rows, 1300, commit));
    kb::capture().sample({}, true, 1400);
    kb::capture().sample(in, true, 1500);
    assert(editor.poll(rows, 1500, commit) && last == "a");
    begin();
    in = {};
    in.pad_rt = 0.6f;
    kb::capture().sample(in, true, 1250);
    assert(editor.poll(rows, 1250, commit) && last == "rt");
    begin();
    in = {};
    in.wheel = -.25f;
    kb::capture().sample(in, true, 1250);
    assert(editor.poll(rows, 1250, commit) && last == "wheel");
    begin();
    in = {};
    in.pressed = SWOFTY_MOUSE_X1;
    kb::capture().sample(in, true, 1250);
    assert(editor.poll(rows, 1250, commit) && last == "side");
    for (auto &item : swofty::keybind::mouse) {
        auto token = kb::capture().begin(3000);
        kb::capture().sample({}, true, 3000);
        in = {};
        in.pressed = item.mask;
        kb::capture().sample(in, true, 3200);
        assert(kb::capture().poll(token, 3200) == item.token);
    }
    for (auto &item : swofty::keybind::pad) {
        auto token = kb::capture().begin(4000);
        kb::capture().sample({}, true, 4000);
        in = {};
        in.pad_buttons = item.mask;
        kb::capture().sample(in, true, 4200);
        bool reserved = item.mask == SWOFTY_PAD_B || item.mask == SWOFTY_PAD_START;
        assert(kb::capture().poll(token, 4200) == (reserved ? "cancel" : item.token));
        assert(!kb::capture().holding(4200));
    }
    // Both reserved buttons remain selectable without pressing them.
    {
        std::vector<Row> pads{{"shift",
                               "Shift",
                               0,
                               "keybind",
                               {"none", "pad.b", "pad.start"},
                               {"Off", "Pad B", "Pad Start"},
                               {"clear", "b", "start"}}};
        editor.select(pads, 0, 1, 4300);
        editor.accept(pads, 4400, commit);
        assert(last == "b");
        editor.select(pads, 0, -1, 4500);
        editor.accept(pads, 4600, commit);
        assert(last == "start");
    }
    begin();
    in = {};
    hud::input::set_bit(in.keys_pressed, 49, true);
    kb::capture().sample(in, true, 1250);
    assert(editor.poll(rows, 1250, commit) && last.empty() && editor.warning);
    assert(editor.message.find("Shift down") != std::string::npos);
    editor.accept(rows, 2000, commit);
    assert(last == "digit" && rows[1].current == 2);
    begin();
    kb::capture().sample(in, false, 1250);
    assert(editor.poll(rows, 1250, commit) && last.empty());
    assert(!kb::capture().holding(1250));
    begin();
    assert(editor.poll(rows, 11000, commit) && !kb::capture().listening(11000) && last.empty());
    begin();
    in = {};
    hud::input::set_bit(in.keys_pressed, 46, true);
    kb::capture().sample(in, true, 1250);
    assert(editor.poll(rows, 1250, commit) && last == "clear");
    begin();
    in = {};
    hud::input::set_bit(in.keys_pressed, 27, true);
    kb::capture().sample(in, true, 1250);
    assert(editor.poll(rows, 1250, commit) && last.empty());
    assert(!kb::capture().holding(1250));
    editor.select(rows, 0, 1, 2000);
    editor.accept(rows, 2200, commit);
    assert(editor.warning && last.empty());
    editor.clear();
    editor.select(rows, 0, -1, 3000);
    editor.accept(rows, 3200, commit);
    assert(last == "clear");
    {
        kb::Editor closing;
        closing.select(rows, 0, 0, 4000);
        assert(kb::capture().listening(4100));
    }
    assert(!kb::capture().listening(4100));
    SwoftyInput frame{};
    frame.pad_rt = 0.6f;
    frame.wheel = 1;
    frame.buttons = SWOFTY_MOUSE_X1;
    hud::input::set_bit(frame.keys_down, 49, true);
    assert(Binding::parse("pad.rt").pressed(frame) && !Binding::parse("pad.rt").pressed(frame, true));
    assert(Binding::parse("key.49").down(frame) && Binding::parse("mouse.x1").down(frame));
    assert(Binding::parse("wheel.up").pressed(frame) && !Binding::parse("wheel.down").pressed(frame));
    assert(!Binding::parse("wheel.up").down(frame) && !Binding::parse("key.049").down(frame));
    std::puts("keybind_capture_test: ok");
}
