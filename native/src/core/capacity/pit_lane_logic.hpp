#pragma once

#include <cstdint>

// The arithmetic of the pit lane capacity hooks (pit_lane.cpp), with no Windows calls, so the host unit test runs it.
namespace swofty_core::capacity::pit_lane {

inline constexpr uint32_t SAFETY_CAR_GARAGE = 99;
inline constexpr uint32_t STOCK_SAFETY_CAR_SLOT = 12;
inline constexpr uint32_t STOCK_GARAGE_WORDS = 14;
inline constexpr uint32_t STOCK_RECORDS = 27;

// The garage state slot of a car record's pit lane garage index (+0xe0), as the game maps it: half the index, and the
// safety car's box for 99. A car without a garage has 0x7fffffff and gets a slot no table holds.
constexpr uint32_t garage_slot(uint32_t garage, uint32_t safety_car_slot)
{
    return garage == SAFETY_CAR_GARAGE ? safety_car_slot : garage >> 1;
}

constexpr bool slot_usable(uint32_t slot, uint32_t words) { return slot < words; }

// What the crew ready handler may touch: the records it reads and the garage state words it writes, stock or grown.
struct CrewReadyShape {
    uint32_t records = STOCK_RECORDS;
    uint32_t record_offset = 0x938;
    uint32_t garage_offset = 0x210;
    uint32_t garage_words = STOCK_GARAGE_WORDS;
    uint32_t safety_car_slot = STOCK_SAFETY_CAR_SLOT;
};

struct CrewReadyStep {
    bool record = false;
    uint32_t record_at = 0;
    bool garage = false;
    uint32_t slot = 0;
};

// Where the handler reads the vehicle's record; the slot comes once the record's garage index is known.
constexpr CrewReadyStep crew_ready_record(const CrewReadyShape &s, uint8_t vehicle)
{
    CrewReadyStep r;
    if (vehicle >= s.records)
        return r;
    r.record = true;
    r.record_at = s.record_offset + uint32_t(vehicle) * 0x10;
    return r;
}

constexpr CrewReadyStep crew_ready_slot(const CrewReadyShape &s, CrewReadyStep r, uint32_t garage)
{
    r.slot = garage_slot(garage, s.safety_car_slot);
    r.garage = r.record && slot_usable(r.slot, s.garage_words);
    return r;
}

}
