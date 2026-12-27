#include "core/capacity/vehicle_table.hpp"
#include "core/guards/guard.hpp"
#include "core/guards/lines.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include "core/guards/session/saved_race_logic.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <algorithm>
#include <atomic>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <string>
#include <vector>

// Saved race log (re/bindings/car/Car_State_Read_Snapshot.json).
//
// A mid-race save holds the replay recorder's buffers, and the recorder's VehicleRecordable writes every car one after
// the other into one state, with no length per car. The reader goes by the car it has now: when that car's list of
// parts is shorter than the one that was saved, it can stop short in a car with parts off, and that car's body damage
// and tyres and each later car are then read from the wrong place. Three restored races in player logs may be that: the
// cars before a retired one were right, every one after it had an impossible speed, wheel spin and tyre state.
//
// The writer runs for every car on every recorded frame of a race, so it isn't hooked. When the game saves mid-race
// (Game_MidSessionSave_GetReplayBuffers) the log reads each car's list of parts instead. After a mid-race save is loaded
// (Game_MidSessionSave_Validate) it follows the first states Car_State_Read_Snapshot reads, with the lists of parts of
// that moment, and compares where each car's record ends by its own bytes with where the game went on. The reader also
// runs for every played frame of a replay or flashback; there the hook tests one flag and goes on to the game's code.
// The tyres are in the list only when the game's setting Game.VehicleDamage.tyres is on. It writes nothing to the game.
//
// Off unless SWOFTY_SAVED_RACE_LOG=1, until a race was saved and restored in game with it: nothing is hooked then.

namespace {

namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace sr = runtime::saved_race;

constexpr const char *MIXIN = "swofty_core.dll (saved race log)";
constexpr const char *READ_CAR = "Car_State_Read_Snapshot";
constexpr const char *SAVE = "Game_MidSessionSave_GetReplayBuffers";
constexpr const char *LOAD = "Game_MidSessionSave_Validate";

constexpr const char *GATE_BINDINGS[] = {READ_CAR, SAVE, LOAD};
constexpr runtime::Sig TYRE_SETTING{"Game.VehicleDamage.tyres",
                                    "4C 8D 05 ?? ?? ?? ?? 41 B1 01 E8 ?? ?? ?? ?? 48 8B 86 C8 00 00 00",
                                    0x5faa608,
                                    runtime::Sig::riprel,
                                    0,
                                    3,
                                    7};
const runtime::build_proof::Gate GATE{"the saved race log", &sr::LAYOUT, GATE_BINDINGS};

constexpr size_t CURSOR = 0x8, FULL = 0x20, VERSION = 0x22;
constexpr size_t MARKED = 0x94;
constexpr size_t CAR_ID = 0xe8, CAR_STATE = 0x120, CAR_PARTS = 0x2e0, CAR_TYRES = 0x5d8, CAR_BODY = 0x5e0;
constexpr uint32_t RETIRED = 1;
constexpr size_t PART_OFF = 0x38, PART_PLACE = 0x4c;
constexpr size_t BODY_PARTS = 0x58, BODY_PART = 0x60, PIECES = 0x10, PIECE = 0x40;
constexpr size_t VALUE = 0x40, VALUE_FROM = 0x38, VALUE_TO = 0x39, VALUE_FULL = 0x3a;
constexpr int SAVES_LOGGED = 60;

struct Values {
    size_t list, bytes;
};
constexpr Values VALUES[] = {{0x18, 1}, {0x38, 2}, {0x58, 4}, {0x78, 8}};

using ReadCar = void(void *, void *, float);
using SaveFn = uint64_t(uint64_t, uint64_t, uint64_t, uint64_t);
ReadCar *orig_read = nullptr;
SaveFn *orig_save = nullptr, *orig_load = nullptr;

struct Read {
    sr::State state;
    std::vector<sr::Car> cars;
    uint32_t expected = 0;
    uint32_t version = 0;
    bool wrong = false;
};

std::mutex lock;
Read reading;
std::vector<uint8_t> view;
sr::Window window;
std::atomic<bool> watching{false};
uintptr_t tyre_setting = 0;
guards::LogFirst<SAVES_LOGGED> saves{"mid-race saves"};

template <class T> T field(uintptr_t at)
{
    T v{};
    return mem::read(at, v) ? v : T{};
}

uint32_t entries(uintptr_t list, size_t size)
{
    uintptr_t begin = field<uintptr_t>(list), end = field<uintptr_t>(list + 8);
    return begin && end > begin ? uint32_t(std::min((end - begin) / size, sr::MOST_PARTS)) : 0;
}

sr::Shape shape_of(uintptr_t record, uint8_t version, uint8_t full)
{
    sr::Shape s;
    s.version = version;
    for (const Values &v : VALUES) {
        uintptr_t at = field<uintptr_t>(record + v.list);
        for (uint32_t i = entries(record + v.list, VALUE); i; i--, at += VALUE)
            if (field<uint8_t>(at + VALUE_FULL) == full && field<uint8_t>(at + VALUE_FROM) <= version &&
                version < field<uint8_t>(at + VALUE_TO))
                s.values += uint32_t(v.bytes);
    }
    uintptr_t car = field<uintptr_t>(record);
    s.tyres = field<uintptr_t>(car + CAR_TYRES) != 0;
    uintptr_t body = field<uintptr_t>(car + CAR_BODY);
    s.body = body != 0;
    s.body_parts = body ? entries(body + BODY_PARTS, BODY_PART) : 0;
    if (s.body_parts > sr::MOST_BODY_PARTS)
        s.body_parts = 0;
    for (uint32_t i = 0; i < s.body_parts; i++)
        s.body_pieces[i] = entries(field<uintptr_t>(body + BODY_PARTS) + i * BODY_PART + PIECES, PIECE);
    return s;
}

sr::Parts parts_of(uintptr_t car)
{
    sr::Parts p;
    p.count = entries(car + CAR_PARTS, sizeof(uintptr_t));
    uintptr_t list = field<uintptr_t>(car + CAR_PARTS), kind = field<uintptr_t>(field<uintptr_t>(list));
    for (uint32_t i = 0; i < p.count; i++) {
        uintptr_t part = field<uintptr_t>(list + i * sizeof(uintptr_t));
        if (field<uintptr_t>(part) == kind)
            p.model = sr::add_place(p.model, field<uint32_t>(part + PART_PLACE));
        else
            p.tyres++;
        if (field<uint8_t>(part + PART_OFF)) {
            p.off++;
            p.last_off = int(i);
        }
    }
    return p;
}

sr::Car car_of(uintptr_t car)
{
    return {.id = field<uint8_t>(car + CAR_ID), .retired = field<uint32_t>(car + CAR_STATE) == RETIRED, .parts = parts_of(car)};
}

int tyres_on() { return tyre_setting ? int(field<uint8_t>(tyre_setting)) : -1; }

void tell_saved()
{
    auto told = saves.note();
    if (!told)
        return;
    swofty_core::capacity::VehicleTable t = swofty_core::capacity::live_vehicle_table();
    std::vector<sr::Car> cars;
    for (uint32_t i = 0, n = field<uint8_t>(t.count); i < n && i < sr::MOST_CARS; i++)
        if (uintptr_t car = field<uintptr_t>(t.table + i * sizeof(uintptr_t)))
            cars.push_back(car_of(car));
    swofty::log("[replay] mid-race save of %zu cars, tyre damage setting %d; %s%s", cars.size(), tyres_on(),
                sr::lists(cars).c_str(), told.tail);
    for (const sr::Car &c : cars)
        if (c.retired)
            swofty::log("[replay] saved %s", sr::saved_line(c).c_str());
}

uint64_t save(uint64_t self, uint64_t node, uint64_t out, uint64_t rest)
{
    uint64_t result = orig_save(self, node, out, rest);
    tell_saved();
    return result;
}

uint64_t load(uint64_t self, uint64_t node, uint64_t version, uint64_t rest)
{
    uint64_t result = orig_load(self, node, version, rest);
    std::lock_guard hold(lock);
    reading = {};
    window.loaded(uint32_t(result), GetTickCount64());
    watching = window.left() > 0;
    if (uint32_t(result))
        swofty::log("[replay] mid-race save not restored: the game's result is 0x%x", uint32_t(result));
    return result;
}

size_t copy_from(uint64_t begin)
{
    constexpr size_t STEP = 0x200;
    view.resize(sr::MOST_RECORD);
    size_t n = 0;
    while (n < view.size() && mem::readable(begin + n, STEP)) {
        std::memcpy(view.data() + n, reinterpret_cast<const void *>(begin + n), STEP);
        n += STEP;
    }
    return n;
}

void finish_read()
{
    if (reading.cars.empty())
        return;
    swofty::log("[replay] restored race, record version %u, tyre damage setting %d; %s; %s%s", reading.version, tyres_on(),
                sr::lists(reading.cars).c_str(), sr::lengths(reading.cars).c_str(),
                reading.wrong ? "" : "; every car was read from the start of its own record");
    reading = {};
    window.state_done();
    watching = window.left() > 0;
}

bool still_open()
{
    sr::Window::Now now = window.at(GetTickCount64());
    if (now == sr::Window::Now::open)
        return true;
    if (now == sr::Window::Now::ran_out)
        swofty::log("[replay] restored race: %s", reading.cars.empty()
                                                      ? "no whole state was read in 2 minutes after the load"
                                                      : "the state being read 2 minutes after the load isn't whole");
    reading = {};
    watching = false;
    return false;
}

void follow(uintptr_t rec, uint8_t version, uint8_t full, uint64_t begin, uint64_t end)
{
    std::lock_guard hold(lock);
    if (!still_open())
        return;
    if (sr::Holds h = sr::holds(field<uint8_t>(rec + MARKED), full); h != sr::Holds::whole) {
        if (window.first(h))
            swofty::log("[replay] restored race: a state holds %s, so it isn't followed", sr::holds_text(h));
        return;
    }
    if (reading.state.cars() && !reading.state.follows(begin))
        finish_read();
    if (window.left() <= 0)
        return;
    if (reading.state.add(begin, end)) {
        uint32_t count = field<uint32_t>(uintptr_t(begin) - 4);
        reading.version = version;
        reading.expected = count && count < sr::MOST_CARS ? count : uint32_t(sr::MOST_CARS);
    }
    size_t size = copy_from(begin);
    sr::Shape shape = shape_of(rec, version, full);
    sr::Car car = car_of(field<uintptr_t>(rec));
    car.start = reading.state.start(begin);
    car.length = size_t(end - begin);
    car.record = sr::record_of(view.data(), size, shape);
    bool last = reading.state.cars() >= reading.expected;
    sr::Found next = last ? sr::Found{} : sr::next_car(view.data(), size, car.length);
    bool differs = next.next != sr::Next::right || (last && car.record.length != car.length);
    if (differs || car.retired)
        swofty::log("[replay] restored %s", differs ? sr::wrong_line(car, next).c_str() : sr::car_line(car).c_str());
    reading.wrong |= differs;
    reading.cars.push_back(car);
    if (last)
        finish_read();
}

void read_car(void *record, void *stream, float blend)
{
    if (!watching.load(std::memory_order_relaxed))
        return orig_read(record, stream, blend);
    uintptr_t rec = uintptr_t(record), in = uintptr_t(stream);
    uint64_t begin = *reinterpret_cast<uint64_t *>(in + CURSOR);
    orig_read(record, stream, blend);
    uint64_t end = *reinterpret_cast<uint64_t *>(in + CURSOR);
    if (end > begin && end - begin <= sr::MOST_BYTES)
        follow(rec, *reinterpret_cast<uint8_t *>(in + VERSION), *reinterpret_cast<uint8_t *>(in + FULL), begin, end);
}

class SavedRaceLog final : public guards::SiteGuard {
public:
    SavedRaceLog()
        : SiteGuard(guards::CoreSetId::saved_race,
                    {
                        .set = MIXIN,
                        .name = "[replay] saved race log",
                        .env = "SWOFTY_SAVED_RACE_LOG",
                        .needs = {READ_CAR, SAVE, LOAD},
                        .mixins = {{READ_CAR, SWOFTY_MIXIN_WRAP, 100, (void *)&read_car, (void **)&orig_read},
                                   {SAVE, SWOFTY_MIXIN_WRAP, 100, (void *)&save, (void **)&orig_save},
                                   {LOAD, SWOFTY_MIXIN_WRAP, 100, (void *)&load, (void **)&orig_load}},
                        .armed = "a mid-race save and the race restored from it are logged with each car's parts, the restored "
                                 "one with each car's place in it",
                    })
    {
    }

private:
    bool admit() override
    {
        const bool on = guards::env_on(sr::ENV);
        if (!on)
            swofty::log("%s", guards::lines::off_by_default("[replay] saved race log", sr::ENV).c_str());
        if (!sr::armed(on, [] { return runtime::holds(GATE); }))
            return false;
        tyre_setting = uintptr_t(runtime::find(TYRE_SETTING, "replay"));
        return true;
    }
};

SavedRaceLog guard;

}
