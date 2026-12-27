#pragma once
#include <vector>

#include "core/hud/hud_drawlist.hpp"
#include "core/runtime/presence_id_logic.hpp"

// The core's calls into the attached lap module (services/lap_host.cpp); each does nothing, or answers no, without one.
namespace runtime {

struct CoreMixins;

namespace lap_host {

void tick();
void session_enter();
void session_watch(bool on);
void session_end();
void lap_line(int car);
bool recording();
bool board_session();
bool player_id(presence_id::Id &out);
void screen(const char *name);
// The wrapper's unranked notice or the module's barred notice, at the top of the overlay frame.
bool notice_wanted();
bool notice_drawing();
void notice_paint(hud::drawlist::Frame &frame, uint64_t now);

}

std::vector<CoreMixins> lap_host_mixins();
void lap_host_commit();

}
