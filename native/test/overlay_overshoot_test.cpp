// SPDX-License-Identifier: MIT
#include <swofty/overlay_path.hpp>

int main()
{
    using namespace swofty::overlay;
    PathVertex path[2]{};
    path[0].out_x = 100;
    path[1].x = 10;
    std::vector<float> xy;
    flatten_path(path, 2, false, xy);
    if (*std::max_element(xy.begin(), xy.end()) < 40)
        return 1;
    path[0].out_x = 5;
    return flatten_path(path, 2, false, xy) == 2 ? 0 : 1;
}
