// Host-native unit test for the pit lane capacity hooks' arithmetic (native/src/core/capacity/pit_lane_logic.hpp).
// Built and run by native/test/run_tests.sh pit_lane.

#include "core/capacity/pit_lane_logic.hpp"
#include "core/capacity/plans_pit.hpp"

#include <cstdint>
#include <cstdio>

namespace pl = swofty_core::capacity::pit_lane;
namespace pit = swofty_core::capacity::pit;
namespace cap = swofty_core::capacity;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    static_assert(pl::garage_slot(0, 12) == 0 && pl::garage_slot(25, 12) == 12 && pl::garage_slot(99, 32) == 32);
    expect(pl::garage_slot(0x7fffffff, 12) == 0x3fffffff, "a car without a garage gets a slot no table holds");
    expect(!pl::slot_usable(0x3fffffff, pit::BOXES + 1), "that slot is refused");
    {
        pl::CrewReadyShape stock;
        pl::CrewReadyStep s = pl::crew_ready_record(stock, 26);
        expect(s.record && s.record_at == 0x938 + 26 * 0x10, "the stock handler reads record 26 at +0xae8");
        expect(!pl::crew_ready_record(stock, 27).record, "the stock shape stops at 27 records");
        s = pl::crew_ready_slot(stock, s, 99);
        expect(s.garage && s.slot == 12, "the stock safety car writes slot 12");
        s = pl::crew_ready_slot(stock, pl::crew_ready_record(stock, 3), 27);
        expect(s.garage && s.slot == 13, "slot 13 is the last stock garage state word");
        s = pl::crew_ready_slot(stock, pl::crew_ready_record(stock, 3), 28);
        expect(!s.garage, "slot 14 is past the stock garage states");
    }
    {
        pl::CrewReadyShape grown;
        grown.records = cap::VEHICLES;
        grown.record_offset = pit::MGR_PAIRS + 8;
        grown.garage_offset = pit::SYS_GARAGE;
        grown.garage_words = pit::BOXES + 1;
        grown.safety_car_slot = pit::SAFETY_CAR_BOX;
        pl::CrewReadyStep s = pl::crew_ready_record(grown, 63);
        expect(s.record && s.record_at == 0x2258 + 63 * 0x10, "the grown shape reads record 63 in the moved pairs");
        expect(!pl::crew_ready_record(grown, 64).record, "vehicle 64 has no record");
        s = pl::crew_ready_slot(grown, s, 59);
        expect(s.garage && s.slot == 29, "garage 59 writes the 30th team's slot");
        s = pl::crew_ready_slot(grown, s, 99);
        expect(s.garage && s.slot == 32, "the safety car writes its own slot past the teams");
        expect(s.slot * 4 + 4 <= (pit::BOXES + 1) * 4, "the safety car's garage state word lies inside the moved states");
    }
    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
