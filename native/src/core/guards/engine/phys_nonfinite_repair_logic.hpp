#pragma once

#include "core/guards/engine/phys_nonfinite_logic.hpp"

#include <mutex>

// The repair of a car whose velocity is not finite while its position is: before the update's steps the velocity that
// is not finite and every wheel value that is not finite are set to zero. It keeps a non-finite car velocity from being
// carried into the next step, not from being made.
namespace runtime::phys_nonfinite::repair {

constexpr uintptr_t WHEEL_SPIN = 0x188, WHEEL_SLIP_ANGLE = 0x3b0, WHEEL_SLIP_RATIO = 0x3b4;
// Lines per launch.
constexpr int LOG_LINES = 128;

enum class Action : uint8_t { none, repair, position_bad };

// `bad` is the chassis's fields (fields()). A car whose values are all finite is never touched, nor one whose position
// is not finite: no velocity of zero brings it back.
inline Action action(uint8_t bad)
{
    if (bad & position)
        return Action::position_bad;
    return bad ? Action::repair : Action::none;
}

// Sets to zero the velocity of `bad` that is not finite; a finite one stays.
inline void zero_velocities(uintptr_t body, uint8_t bad)
{
    if (bad & linear)
        std::memset(reinterpret_cast<void *>(body + BODY_LINEAR), 0, 3 * sizeof(float));
    if (bad & angular)
        std::memset(reinterpret_cast<void *>(body + BODY_ANGULAR), 0, 3 * sizeof(float));
}

constexpr uintptr_t HANDLE_OWNER = 0x8;

// Whether the body's handle leads back to it and to `car` (re/db/structs/NePhysBody.h: handle +0x8 owner, the CarLive
// of a car, +0x18 the body). `read` is false for an address it can't read.
template <class Read> bool leads_back(uintptr_t body, uintptr_t car, Read &&read)
{
    uintptr_t handle = 0, back = 0, owner = 0;
    return car && read(body + BODY_HANDLE, handle) && handle && read(handle + HANDLE_BODY, back) && back == body &&
           read(handle + HANDLE_OWNER, owner) && owner == car;
}

// Sets the wheel's spin, slip angle and slip ratio to zero where they are not finite; how many it set.
inline int zero_wheel(uintptr_t wheel)
{
    int n = 0;
    for (uintptr_t off : {WHEEL_SPIN, WHEEL_SLIP_ANGLE, WHEEL_SLIP_RATIO}) {
        float v;
        std::memcpy(&v, reinterpret_cast<const void *>(wheel + off), sizeof v);
        if (std::isfinite(v))
            continue;
        std::memset(reinterpret_cast<void *>(wheel + off), 0, sizeof v);
        n++;
    }
    return n;
}

// What each car of the session had done to it, by table slot: a line the first time and at 10, 100 and 1000 repairs,
// and at the session's end the count with the first step. `name` names the car and is only asked for a line that is
// printed.
class Tally {
public:
    using Log = void (*)(const std::string &line);

    constexpr explicit Tally(Log log) : log_(log) {}

    // Counts one repair of the car's velocities `bad`, which `write` makes, returning the wheel values it set.
    template <class Name, class Write>
    void repaired(uint64_t session, int slot, uint64_t step, uint8_t bad, Name &&name, Write &&write)
    {
        std::lock_guard<std::mutex> hold(lock_);
        Car *car = of(session, slot);
        const uint64_t n = car ? ++car->repairs : 0;
        if (n == 1)
            car->first_step = step;
        const bool print = (n == 1 || n == 10 || n == 100 || n == 1000) && lines_ < LOG_LINES;
        const std::string who = print ? name() : std::string();
        const int wheels = write();
        if (!print)
            return;
        char head[64], tail[200];
        std::snprintf(head, sizeof head, "[phys] repair: step %llu: ", (unsigned long long)step);
        std::snprintf(tail, sizeof tail,
                      ": %s not finite, position finite; set to zero with %d wheel value(s), %llu repair(s) this session",
                      field_names(bad).c_str(), wheels, (unsigned long long)n);
        say(head + who + tail);
    }

    template <class Name> void position_bad(uint64_t session, int slot, uint64_t step, Name &&name)
    {
        std::lock_guard<std::mutex> hold(lock_);
        Car *car = of(session, slot);
        if (car)
            once(car->position_said, step, name, ": position not finite, so the car is left as it is");
    }

    template <class Name> void not_the_car(uint64_t session, int slot, uint64_t step, Name &&name)
    {
        std::lock_guard<std::mutex> hold(lock_);
        Car *car = of(session, slot);
        if (car)
            once(car->stranger_said, step, name,
                 ": velocity not finite, but the body does not lead back to this car, so nothing is written");
    }

    void end_session()
    {
        std::lock_guard<std::mutex> hold(lock_);
        flush();
    }

private:
    struct Car {
        uint64_t repairs = 0, first_step = 0;
        bool position_said = false, stranger_said = false;
    };

    template <class Name> void once(bool &said, uint64_t step, Name &&name, const char *what)
    {
        if (said || lines_ >= LOG_LINES)
            return;
        said = true;
        char head[64];
        std::snprintf(head, sizeof head, "[phys] repair: step %llu: ", (unsigned long long)step);
        say(head + name() + what);
    }

    // The slot's record; a new session first closes the one before it.
    Car *of(uint64_t session, int slot)
    {
        if (session != session_) {
            flush();
            session_ = session;
        }
        return slot >= 0 && slot < int(MAX_CARS) ? &cars_[slot] : nullptr;
    }

    void flush()
    {
        for (int slot = 0; slot < int(MAX_CARS); slot++) {
            const Car &c = cars_[slot];
            if (c.repairs) {
                char buf[160];
                std::snprintf(buf, sizeof buf,
                              "[phys] repair: session over: the car in table slot %d was repaired %llu time(s), first at "
                              "step %llu",
                              slot, (unsigned long long)c.repairs, (unsigned long long)c.first_step);
                say(buf);
            }
            cars_[slot] = {};
        }
    }

    void say(const std::string &line)
    {
        if (lines_ >= LOG_LINES)
            return;
        log_(++lines_ == LOG_LINES ? line + " (further repair lines are not logged)" : line);
    }

    Log log_;
    std::mutex lock_;
    Car cars_[MAX_CARS] = {};
    uint64_t session_ = 0;
    int lines_ = 0;
};

}
