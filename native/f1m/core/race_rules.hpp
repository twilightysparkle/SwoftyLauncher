#pragma once
#include <cstdint>
#include <functional>
#include <map>
#include <string>
#include <string_view>
#include <vector>

#include <swofty/json.hpp>

#include "platform.hpp"
#include "status.hpp"
#include "ue.hpp"

namespace f1m {

namespace race_rules {
inline constexpr uint64_t SCAN_MS = 3000;
inline constexpr float WATER_LIMIT_OFF = -1.0f;
// Before a simulated race the game divides a unit's condition by its wear of a lap for the laps it can still do, and keeps
// 16 bits of them: a wear of 0 comes out as no laps for any car, and one under about 0.000016 as a wrong number.
inline constexpr float SKIPPED_WEAR = 0.00005f, SKIPPED_SPREAD = 0.0f;
// A car's count of used units is a byte and has to reach the limit for a penalty.
inline constexpr uint8_t NO_LIMIT = 255;
// ErsLimit in Regulations_Enum_Changes.
inline constexpr uint8_t ERS_LIMIT_CHANGE = 4;
} // namespace race_rules

class RaceRules {
public:
    RaceRules(Platform &p, Reflection r) : p_(p), r_(std::move(r)) {}

    Status set(std::string_view json, std::string *result);
    Status restore(std::string *result);
    std::string status_json() const;
    Status probe(std::string_view json, std::string *result);
    bool active() const { return drs_off_ || ers_off_; }
    bool ers_off() const { return ers_off_; }
    // Leaves the ERS wear of simulated sessions to the game, also without ERS.
    void stock_skipped_wear(bool on) { stock_skipped_wear_ = on; }
    void tick(uint64_t now_ms);
    void on_log(std::function<void(const std::string &)> f) { log_ = std::move(f); }

private:
    // What tells the object a value was written into from whatever holds its memory later.
    struct Owner {
        uintptr_t obj = 0, cls = 0, outer = 0;
        uint64_t name = 0;
        int32_t index = -1, serial = 0;
    };
    struct Saved {
        Owner owner;
        uintptr_t at = 0;
        uint32_t size = 0;
        uint64_t stock = 0;
        uint64_t wrote = 0;
        // The map whose elements the value is among and where they were; 0 for a value in the object itself.
        uintptr_t map = 0, elements = 0;
    };

    bool find_classes();
    void scan();
    Owner owner_of(int32_t index, uintptr_t obj) const;
    bool alive(const Saved &s) const;
    void forget_dead(uintptr_t at);
    void write_float(const Owner &o, std::string_view prop, float value);
    bool write_float_at(Saved s, float value, float *before);
    // The wear of a session the game works out instead of racing it, for every track.
    bool lower_skipped_wear(const Owner &o);
    void write_array_empty(const Owner &o, std::string_view prop);
    void note(Saved s);
    void put_back(std::vector<std::string> *failed);
    void say(const std::string &line) const;

    Platform &p_;
    Reflection r_;
    std::function<void(const std::string &)> log_;
    bool drs_off_ = false, ers_off_ = false, stock_skipped_wear_ = false;
    uint64_t last_scan_ms_ = 0;
    std::map<uintptr_t, Saved> saved_;
    int drs_targets_ = 0, ers_targets_ = 0;
    bool classes_ready_ = false;
    std::vector<uintptr_t> classes_;
    uintptr_t skipped_class_ = 0;
};

} // namespace f1m
