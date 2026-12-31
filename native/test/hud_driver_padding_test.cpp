// SPDX-License-Identifier: MIT
#include <swofty/hud_format.hpp>

int main()
{
    using swofty::hud::format::driver_code;
    char out[4];
    driver_code("", "Max Verstappen \t", out);
    if (std::string_view(out) != "VER")
        return 1;
    driver_code("lec", "  ", out);
    return std::string_view(out) == "LEC" ? 0 : 1;
}
