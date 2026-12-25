#include "weather.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdio>
#include <vector>

#include "race.hpp"

namespace f1m::weather {
namespace {

uint32_t fnv(const uint8_t *data, size_t n)
{
    uint32_t h = 0x811c9dc5;
    for (size_t i = 0; i < n; i++)
        h = (h ^ data[i]) * 0x01000193;
    return h;
}

struct Plan {
    uintptr_t steps = 0;
    int32_t count = 0;
    float length = 0;
};

bool read(Platform &p, uintptr_t sky, Plan *out)
{
    return p.get(sky + PLAN, &out->steps) && out->steps && p.get(sky + PLAN_COUNT, &out->count) && out->count > 0 &&
           out->count <= MAX_PLAN && p.get(sky + LENGTH, &out->length) && std::isfinite(out->length) && out->length > 0;
}

// The planned state at `clock`, by the step the page itself takes.
int planned(Platform &p, const Plan &plan, float clock)
{
    const float step = std::clamp(std::round(float(plan.count) * clock / plan.length), 0.0f, float(plan.count - 1));
    uint8_t state = 0;
    return p.get(plan.steps + static_cast<uintptr_t>(step) * PLAN_STRIDE, &state) ? state : -1;
}

} // namespace

std::string plan(Platform &p, uintptr_t sim)
{
    Plan have;
    uint32_t seed = 0;
    uint8_t number = 0;
    if (!sim || !read(p, sim + SKY, &have) || !p.get(sim + SKY + SEED, &seed) || !p.get(sim + SKY + NUMBER, &number))
        return {};
    std::vector<uint8_t> steps(static_cast<size_t>(have.count) * PLAN_STRIDE), states;
    if (!p.read(have.steps, steps.data(), steps.size()))
        return {};
    for (size_t i = 0; i < steps.size(); i += PLAN_STRIDE)
        states.push_back(steps[i]);
    // Half of the seed's sum: enough to compare, too little to find the seed by.
    const uint32_t sum = fnv(reinterpret_cast<const uint8_t *>(&seed), sizeof seed);
    char out[96];
    std::snprintf(out, sizeof out, "session %u, seed %04x, %.0f s, %d steps %08x", unsigned(number),
                  unsigned((sum >> 16 ^ sum) & 0xffff), double(have.length), int(have.count),
                  unsigned(fnv(states.data(), states.size())));
    return out;
}

std::string Page::follow(Platform &p, uintptr_t sim, uintptr_t show)
{
    if (off_)
        return {};
    float clock = 0;
    int32_t seconds = 0;
    std::array<uint8_t, recording::WEATHER_STRIDE> now{};
    if (!p.get(sim + sim::CLOCK, &clock) || !std::isfinite(clock) || clock < 0 ||
        !p.get(sim + recording::WEATHER_NUM, &seconds) || seconds <= 0 || seconds > int32_t(recording::MAX_SECOND) + 1)
        return {};
    const auto second = std::min(static_cast<uintptr_t>(std::min(clock, float(recording::MAX_SECOND))), uintptr_t(seconds - 1));
    if (!p.get(sim + recording::WEATHER + second * recording::WEATHER_STRIDE, &now))
        return {};
    Plan have;
    const int state = now[recording::WEATHER_STATE], plans = read(p, sim + SKY, &have) ? planned(p, have, clock) : -1;
    if (state == state_ && plans == planned_ && clock >= at_ && clock < at_ + EVERY)
        return {};
    const auto fail = [&](const char *why) {
        off_ = true;
        return std::string(why);
    };
    uintptr_t page = 0, of = 0, session = 0, of_session = 0, sky = 0, teams = 0, own = 0, methods = 0;
    uint8_t team = 0, count = 0;
    if (plans < 0)
        return fail("this session has no weather of its own");
    if (!p.get(sim + PAGE, &page) || !page)
        return fail("the race has no page");
    if (!p.get(page + OF_SIM, &of) || of != sim || !p.get(sim + sim::SESSION, &session) || !session ||
        !p.get(page + OF_SESSION, &of_session) || of_session != session || !p.get(page + OF_SKY, &sky) || sky != sim + SKY)
        return fail("the race's page is not laid out as expected");
    if (!p.get(page + OWN, &team) || !p.get(session + sim::TEAM_COUNT, &count) || team >= count || !p.get(page + TEAMS, &teams) ||
        !teams || !p.get(teams + team * sizeof own, &own) || !own || !p.get(own, &methods) || !methods)
        return fail("the page has no forecast for the player's team");
    if (!p.write(sim + SKY + NOW, now.data(), now.size()))
        return fail("the weather does not write");
    state_ = state;
    planned_ = plans;
    at_ = clock;
    shown_++;
    uintptr_t ret = 0;
    return p.call(show, page, 0, 0, &ret) ? std::string() : fail("the game's function for it faulted");
}

} // namespace f1m::weather
