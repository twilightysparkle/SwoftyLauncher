#pragma once

#include <array>
#include <cstdint>
#include <string>
#include <vector>

#include "core/hud/osd_editor_logic.hpp"
#include "core/runtime/json.hpp"

namespace hud::drawlist {
struct Frame;
}

namespace hud::osd {

// Who put an element on the HUD: the addon's id and name, both empty for the game's own.
struct Source {
    std::string id, name;
    bool operator==(const Source &) const = default;
};

struct Item {
    std::string comp, label;
    Source source;
    uint32_t key = 0;
    Place place;
    bool editable = false, has_box = false, hidden = false;
    float box[4] = {};
};

// What the flow thread saw of the game's HUD editor this frame, for the overlay to draw.
struct Model {
    bool open = false;
    int profile = -1, layout = -1;
    std::array<int, PROFILES> layout_of{-1, -1, -1, -1, -1};
    std::vector<Item> items;
    Library lib;
    uint64_t lib_serial = 0;
    size_t undo = 0, redo = 0;
    std::array<size_t, PROFILES> saved{};
    std::string note;
    uint64_t note_at = 0;
};

enum class Op : uint8_t {
    place,
    show_at,
    profile,
    toggle_layer,
    move_layer,
    remove_layer,
    add_layer,
    delete_preset,
    save_edits,
    clear_edits,
    rename,
    copy_from,
    step,
    undo,
    redo,
    hide,
};

struct Cmd {
    Op op = Op::place;
    std::string comp, text;
    Patch patch;
    int a = 0, b = 0;
    float x = 0, y = 0;
};

void setup();
void start();
bool wants_overlay();
bool drawing();
void paint(hud::drawlist::Frame &f, uint64_t now);

void push(const Cmd &c);
Model snapshot(uint64_t known_serial, bool &lib_changed);

// True while the editor is open and hides the addon slot element with this key from its canvas.
bool slot_hidden(uint32_t element_key);

bool test_read(const std::string &path, std::string &out, std::string &why);
bool test_set(const std::string &path, const json::Value &v, std::string &out, std::string &why);

std::string ui_state_json();
bool ui_target(const std::string &name, float &x, float &y);

}
