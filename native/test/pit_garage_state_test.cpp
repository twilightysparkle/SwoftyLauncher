#include "core/guards/garage/pit_garage_state_logic.hpp"

#include <cstdio>
#include <string>

static int failures;

static void check(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    failures += !ok;
}

using namespace runtime::pit_garage_state;

int main()
{
    check(slot_of(0) == 0 && slot_of(1) == 0 && slot_of(23) == 11, "two boxes share a garage slot");
    check(slot_of(99) == 12, "the box 99 has the slot 12");
    check(slot_of(27) == 13 && slot_usable(slot_of(27)), "the slot 13 the game gives a car past 26 is written");
    check(slot_usable(slot_of(99)) && slot_usable(slot_of(25)), "every slot the game assigns is written");
    check(slot_of(0xffffffffu) == 0x7fffffffu && !slot_usable(slot_of(0xffffffffu)),
          "a car without a garage (box -1) has no slot");
    check(!slot_usable(slot_of(28)) && !slot_usable(slot_of(39)), "a box past the game's garages has no slot");
    check(!slot_usable(0xffffffffffffffffull), "a stray 64-bit slot has none");
    check(slot_usable(32, 34) && !slot_usable(34, 34), "the grown garage states take their own count");
    {
        const std::string stock = "41 8B 86 E0 00 00 00 89 C1 D1 E9 83 F8 63 B8 0C 00 00 00 0F 44 C8 C7 84 88 10 02 00 00";
        check(relocated_pattern(stock, 0x720, 0) ==
                  "41 8B 86 E0 00 00 00 89 C1 D1 E9 83 F8 63 B8 0C 00 00 00 0F 44 C8 C7 84 88 20 07 00 00",
              "the system plan's displacement replaces the stock one");
        check(relocated_pattern(stock, 0x720, 32) ==
                  "41 8B 86 E0 00 00 00 89 C1 D1 E9 83 F8 63 B8 20 00 00 00 0F 44 C8 C7 84 88 20 07 00 00",
              "the manager plan's safety car slot replaces 12");
        check(relocated_pattern("8B 80 E0 00 00 00", 0x720, 32) == "8B 80 E0 00 00 00", "other bytes stay");
    }
    return failures ? 1 : 0;
}
