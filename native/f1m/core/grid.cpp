#include "grid.hpp"

#include <algorithm>

#include "race.hpp"

namespace f1m::grid {

namespace {

bool put(Platform &p, uintptr_t sim, uintptr_t entries, size_t car, int32_t place)
{
    return p.put(entries + car * ENTRY_STRIDE + ENTRY_PLACE, place) &&
           p.put(sim + PLACES + car * PLACES_STRIDE, static_cast<uint8_t>(place));
}

} // namespace

std::optional<std::vector<int32_t>> read(Platform &p, uintptr_t sim, uintptr_t entries)
{
    const unsigned count = car_count(p, sim);
    if (!count || !entries)
        return std::nullopt;
    std::vector<int32_t> out(count);
    for (unsigned i = 0; i < count; i++) {
        const uintptr_t entry = entries + i * ENTRY_STRIDE;
        int32_t car = -1;
        uint8_t kept = 0;
        if (!p.get(entry + ENTRY_CAR, &car) || car != static_cast<int32_t>(i) || !p.get(entry + ENTRY_PLACE, &out[i]) ||
            !p.get(sim + PLACES + i * PLACES_STRIDE, &kept) || out[i] != kept)
            return std::nullopt;
    }
    return out;
}

bool whole(const std::vector<int32_t> &places)
{
    std::vector<bool> taken(places.size());
    for (int32_t at : places) {
        if (at < 0 || static_cast<size_t>(at) >= places.size() || taken[static_cast<size_t>(at)])
            return false;
        taken[static_cast<size_t>(at)] = true;
    }
    return true;
}

std::vector<int32_t> mended(const std::vector<int32_t> &places, const std::vector<uint8_t> &order)
{
    const size_t n = places.size();
    std::vector<int> on(n, -1);
    for (size_t car = 0; car < n; car++) {
        if (places[car] < 0 || static_cast<size_t>(places[car]) >= n)
            continue;
        const auto at = static_cast<size_t>(places[car]);
        if (on[at] < 0 || (at < order.size() && order[at] == car))
            on[at] = static_cast<int>(car);
    }
    std::vector<size_t> turn;
    for (uint8_t car : order)
        if (car < n && std::find(turn.begin(), turn.end(), car) == turn.end())
            turn.push_back(car);
    for (size_t car = 0; car < n; car++)
        if (std::find(turn.begin(), turn.end(), car) == turn.end())
            turn.push_back(car);
    std::vector<int32_t> out(places);
    size_t free = 0;
    for (size_t car : turn) {
        if (std::find(on.begin(), on.end(), static_cast<int>(car)) != on.end())
            continue;
        while (on[free] >= 0)
            free++;
        out[car] = static_cast<int32_t>(free++);
    }
    return out;
}

bool write(Platform &p, uintptr_t sim, uintptr_t entries, const std::vector<int32_t> &before, const std::vector<int32_t> &after)
{
    for (size_t car = 0; car < after.size(); car++) {
        if (after[car] == before[car] || put(p, sim, entries, car, after[car]))
            continue;
        for (size_t back = 0; back <= car; back++)
            if (after[back] != before[back])
                put(p, sim, entries, back, before[back]);
        return false;
    }
    return true;
}

std::string text(const std::vector<int32_t> &places)
{
    std::string out;
    for (int32_t at : places)
        out += (out.empty() ? "" : " ") + std::to_string(int64_t(at) + 1);
    return out;
}

} // namespace f1m::grid
