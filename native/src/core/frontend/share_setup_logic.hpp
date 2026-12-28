#pragma once

#include "core/frontend/name_hash.hpp"

#include <cstdint>
#include <string>
#include <string_view>

// The Share Car Setup choice of the Time Trial team select (packages/core/src/games/f1_25/ui/share_setup.rs builds the
// row). The screen raises REFRESH when it opens and TOGGLE on the row's button.

namespace frontend::share_setup {

constexpr uint32_t REFRESH = name_hash::djb2("share_setup_refresh"), TOGGLE = name_hash::djb2("share_setup_toggle");
constexpr const char *SHOWN = "ui_menu_data.swofty.share_setup_shown", *TITLE = "ui_menu_data.swofty.share_setup_title",
                     *TEXT = "ui_menu_data.swofty.share_setup_text";

struct Lines {
    const char *title, *text;
};

constexpr Lines lines_of(bool share)
{
    return share ? Lines{"Share Car Setup: Yes", "Other drivers can see the setup used for your laps."}
                 : Lines{"Share Car Setup: No", "Your setup will be hidden from other drivers."};
}

enum class Command : uint8_t { refresh, toggle, other };

constexpr Command command(uint32_t hash)
{
    return hash == REFRESH ? Command::refresh : hash == TOGGLE ? Command::toggle : Command::other;
}

inline std::string to_text(bool share) { return share ? "yes\n" : "no\n"; }

// Only a file that says yes shares: a missing, empty or damaged one keeps the setup private.
inline bool from_text(std::string_view text)
{
    while (!text.empty() && (text.back() == '\n' || text.back() == '\r' || text.back() == ' '))
        text.remove_suffix(1);
    return text == "yes";
}

}
