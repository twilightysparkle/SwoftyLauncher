#include "replay.hpp"

#include <cmath>

#include "recording.hpp"

namespace f1m::replay {
namespace {

int32_t count(Platform &p, uintptr_t manager)
{
    int32_t n = 0;
    return manager && p.get(manager + COUNT, &n) && n > 0 && n <= MAX_CLIPS ? n : 0;
}

uintptr_t clip_at(Platform &p, uintptr_t manager, int32_t index)
{
    uintptr_t list = 0;
    if (index < 0 || index >= count(p, manager) || !p.get(manager + CLIPS, &list) || !list)
        return 0;
    return list + static_cast<uintptr_t>(index) * STRIDE;
}

std::optional<Clip> read(Platform &p, uintptr_t at)
{
    Clip c;
    if (!at || !p.get(at + events::TYPE, &c.type) || !p.get(at + events::CAR, &c.car) || !p.get(at + events::OTHER, &c.other) ||
        !p.get(at + START, &c.second) || !std::isfinite(c.second) || c.second < 0)
        return std::nullopt;
    return c;
}

int32_t index(Platform &p, uintptr_t manager)
{
    int32_t i = -1;
    return p.get(manager + INDEX, &i) ? i : -1;
}

} // namespace

uintptr_t manager(Platform &p, uintptr_t messages, uintptr_t sim)
{
    uintptr_t at = 0, of = 0;
    return messages && sim && p.get(messages + OF_MESSAGES, &at) && at && p.get(at + SIM, &of) && of == sim ? at : 0;
}

bool shows(Platform &p, uintptr_t manager)
{
    uint8_t state = 0;
    return manager && p.get(manager + STATE, &state) && state > 0 && state <= LAST_STATE;
}

bool plays_on(Platform &p, uintptr_t manager)
{
    uint8_t runs = 0;
    uintptr_t sim = 0;
    float clock = 0, end = 0;
    const uintptr_t at = shows(p, manager) ? clip_at(p, manager, index(p, manager)) : 0;
    return at && p.get(manager + RUNS, &runs) && runs && p.get(manager + SIM, &sim) && sim &&
           p.get(sim + recording::CLOCK, &clock) && p.get(at + END, &end) && end > clock;
}

std::optional<Clip> current(Platform &p, uintptr_t manager)
{
    return shows(p, manager) ? read(p, clip_at(p, manager, index(p, manager))) : std::nullopt;
}

std::optional<int32_t> find(Platform &p, uintptr_t manager, const Clip &like)
{
    std::optional<int32_t> same, close;
    float same_by = WITHIN, close_by = WITHIN;
    for (int32_t i = 0, n = count(p, manager); i < n; i++) {
        const auto c = read(p, clip_at(p, manager, i));
        const float by = c ? std::fabs(c->second - like.second) : WITHIN + 1;
        if (by > WITHIN || like.car == events::NO_CAR)
            continue;
        if (c->type == like.type && c->car == like.car && by <= same_by) {
            same = i;
            same_by = by;
        } else if ((c->car == like.car || c->other == like.car) && by <= close_by) {
            close = i;
            close_by = by;
        }
    }
    return same ? same : close;
}

bool Cut::now(Platform &p, uintptr_t manager)
{
    const int32_t i = shows(p, manager) ? index(p, manager) : -1;
    if (manager_ == manager && index_ == i && i >= 0)
        return true;
    put_back(p, manager);
    const uintptr_t at = clip_at(p, manager, i);
    float end = 0;
    if (!at || !p.get(at + END, &end) || !p.put(at + END, 0.0f))
        return false;
    manager_ = manager;
    index_ = i;
    end_ = end;
    return true;
}

void Cut::put_back(Platform &p, uintptr_t manager)
{
    if (index_ >= 0 && manager_ == manager)
        if (const uintptr_t at = clip_at(p, manager, index_)) {
            float end = 0;
            // The list may have begun anew since.
            if (p.get(at + END, &end) && end == 0)
                p.put(at + END, end_);
        }
    manager_ = 0;
    index_ = -1;
}

} // namespace f1m::replay
