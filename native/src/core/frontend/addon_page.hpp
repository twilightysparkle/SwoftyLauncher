#pragma once
#include <cstddef>
#include <string>
#include <string_view>

namespace frontend::addon_page {

inline constexpr std::string_view refresh_command = "swofty_settings_poll";

void load(const std::wstring &settings_path);
size_t count();

}
