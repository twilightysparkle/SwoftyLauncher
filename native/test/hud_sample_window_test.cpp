// SPDX-License-Identifier: MIT
#include <swofty/ease.hpp>

int main()
{
    swofty::ease::Window<4> samples;
    samples.push(80, 1);
    samples.push(81, 2);
    samples.push(0, 10);
    if (samples.rate(0, 5))
        return 1;
    samples.push(1, 13);
    return samples.rate(1, 5) == 3.f ? 0 : 1;
}
