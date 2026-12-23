#pragma once

#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <optional>
#include <string>

#include "swofty_api.h"

namespace frontend::graphs {

constexpr uint64_t interval_ms = 100;
constexpr uint64_t stale_ms = 1000;
inline std::atomic<bool> wanted{false};

struct Spec {
    std::string id, label;
    bool milliseconds = false;
    uint32_t colour = 0xffffffff;
};

struct Series {
    Spec graph;
    std::array<float, SWOFTY_SETTING_GRAPH_POINTS> samples{};
    uint32_t span = 0, count = 0;

    // Linear interpolation gives exact readings at all supplied points.
    float at(float x) const
    {
        if (count < 2)
            return 0;
        float pos = std::clamp(x, 0.f, 1.f) * (count - 1);
        auto i = static_cast<uint32_t>(pos);
        return std::lerp(samples[i], samples[std::min(i + 1, count - 1)], pos - i);
    }
};

// The UI selects one graph, the owning plugin supplies data from its own tick,
// and the render thread reads a bounded copy. No DLL callback or pointer survives publish().
class Store {
public:
    bool showing() const { return showing_.load(std::memory_order_acquire); }

    void select(const void *page, const std::string &owner, const Spec &spec, uint64_t revision)
    {
        if (!page || owner.empty() || spec.id.empty() || spec.id.size() > 40 || spec.label.empty() || spec.label.size() > 96) {
            close(page);
            return;
        }
        std::lock_guard lock(mutex_);
        if (page != page_ || owner != owner_ || spec.id != series_.graph.id) {
            page_ = page;
            owner_ = owner;
            series_ = {};
            series_.graph = spec;
        } else if (revision == revision_) {
            return;
        }
        revision_ = revision;
        ++ticket_;
        showing_.store(true, std::memory_order_release);
    }

    void close(const void *page)
    {
        if (!showing())
            return;
        std::lock_guard lock(mutex_);
        if (page != page_)
            return;
        page_ = nullptr;
        series_ = {};
        owner_.clear();
        ++ticket_;
        showing_.store(false, std::memory_order_release);
    }

    bool request(const std::string &owner, SwoftySettingGraphRequest *out, uint64_t now)
    {
        if (!out || out->size < sizeof(*out))
            return false;
        std::lock_guard lock(mutex_);
        if (!ready(owner, now))
            return false;
        auto &g = series_.graph;
        out->milliseconds = g.milliseconds ? 1u : 0u;
        out->ticket = ticket_;
        std::memcpy(out->id, g.id.c_str(), g.id.size() + 1);
        return true;
    }

    bool publish(const std::string &owner, uint64_t ticket, uint32_t span, const float *values, uint32_t count, uint64_t now)
    {
        if (!values || count < 2 || count > SWOFTY_SETTING_GRAPH_POINTS)
            return false;
        std::lock_guard lock(mutex_);
        if (!ready(owner, now) || ticket != ticket_ || (series_.graph.milliseconds ? span > 60000 : span != 100))
            return false;
        std::array<float, SWOFTY_SETTING_GRAPH_POINTS> copy{};
        for (uint32_t i = 0; i < count; ++i) {
            float y = values[i];
            if (!std::isfinite(y) || y < 0.f || y > 1.f)
                return false;
            copy[i] = y;
        }
        series_.span = span;
        series_.count = count;
        series_.samples = copy;
        published_ = now;
        next_ = now + interval_ms;
        ++ticket_;
        return true;
    }

    std::optional<Series> snapshot(uint64_t now)
    {
        if (!showing())
            return std::nullopt;
        std::lock_guard lock(mutex_);
        if (!series_.count || (now >= published_ && now - published_ >= stale_ms))
            return std::nullopt;
        return series_;
    }

private:
    bool ready(const std::string &owner, uint64_t now) const { return page_ && owner_ == owner && now >= next_; }

    std::mutex mutex_;
    std::atomic<bool> showing_{false};
    const void *page_ = nullptr;
    std::string owner_;
    uint64_t revision_ = 0, ticket_ = 0, published_ = 0, next_ = 0;
    Series series_;
};

inline Store &preview()
{
    static Store state;
    return state;
}

}
