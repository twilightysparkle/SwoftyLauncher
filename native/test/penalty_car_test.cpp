// Host-native unit test for the core's penalty car guard (native/src/core/guards/session/penalty_car_logic.hpp).
// Built and run by native/test/run_tests.sh penalty_car.

#include "core/guards/session/penalty_car_logic.hpp"

#include <cstdio>
#include <cstring>
#include <map>

namespace pc = runtime::penalty_car;

int failures = 0;

void expect(bool ok, const char *what)
{
    if (!ok) {
        std::printf("FAIL %s\n", what);
        failures++;
    }
}

std::map<uintptr_t, uint8_t> memory;

template <class T> void put(uintptr_t at, const T &value)
{
    uint8_t bytes[sizeof value];
    std::memcpy(bytes, &value, sizeof value);
    for (size_t i = 0; i < sizeof value; i++)
        memory[at + i] = bytes[i];
}

auto read = [](uintptr_t from, auto &to) {
    uint8_t bytes[sizeof to];
    for (size_t i = 0; i < sizeof to; i++) {
        auto found = memory.find(from + i);
        if (found == memory.end())
            return false;
        bytes[i] = found->second;
    }
    std::memcpy(&to, bytes, sizeof to);
    return true;
};

void car(uintptr_t slot, uintptr_t entry, uint8_t index)
{
    put(slot, entry);
    put(entry + pc::ENTRY_CAR, entry + 0x100);
    put(entry + 0x100 + pc::CAR_DATA, entry + 0x200);
    put(entry + 0x200 + pc::DATA_INDEX, index);
}

int main()
{
    const uintptr_t manager = 0x1000, list = 0x2000;
    put(manager + pc::LIST, list);
    put(manager + pc::LIST_END, list + 3 * sizeof(uintptr_t));
    car(list, 0x10000, 0);
    put(list + 8, uintptr_t(0));
    car(list + 16, 0x20000, 1);
    car(list + 24, 0x30000, 17);

    expect(pc::listed(manager, 0, read), "the first car");
    expect(pc::listed(manager, 1, read), "a car after an empty slot");
    expect(!pc::listed(manager, 17, read), "a car past the list's end is not listed");
    expect(!pc::listed(manager, 0xff, read), "no entry without data here");
    put(list + 8, uintptr_t(0x40000));
    expect(pc::listed(manager, 0xff, read), "an entry without a car reads as the game reads it");
    put(manager + pc::LIST_END, list);
    expect(!pc::listed(manager, 0, read), "an empty list");
    put(manager + pc::LIST_END, list - 8);
    expect(!pc::listed(manager, 0, read), "an end before the start");
    expect(!pc::listed(0x9000, 0, read), "a manager that does not read");

    const uintptr_t site = 0x50000, exit = 0x50800;
    put(site + pc::EXIT_BRANCH, uint16_t(0x840f));
    put(site + pc::EXIT_BRANCH + 2, int32_t(exit - site - pc::AFTER_EXIT_BRANCH));
    put(exit, pc::EXIT_CODE);
    expect(pc::exit_of(site, read) == exit, "the handler's own return");
    put(exit, uint8_t(0x90));
    expect(!pc::exit_of(site, read), "other code at the return");
    put(exit, pc::EXIT_CODE);
    put(site + pc::EXIT_BRANCH, uint8_t(0x75));
    expect(!pc::exit_of(site, read), "another instruction at the branch");

    if (failures)
        return 1;
    std::printf("penalty car guard: ok\n");
    return 0;
}
