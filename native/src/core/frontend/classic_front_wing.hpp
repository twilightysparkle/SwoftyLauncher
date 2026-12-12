// SPDX-License-Identifier: MIT
#pragma once

namespace frontend::classic_front_wing {

inline constexpr const char *owner = "swofty.core";
inline constexpr const char *row_id = "classic_front_wing";

bool start();
void tick();
void adjust(bool right);

}
