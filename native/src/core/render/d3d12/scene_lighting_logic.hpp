#pragma once

#include <array>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <string_view>
#include <utility>
#include <vector>

namespace render::d3d12::scene_lighting {

// Stock tracks use either filename for the same world-space map SRV.
inline constexpr bool is_baked_lightmap_name(std::wstring_view name)
{
    return name.starts_with(L"eaid://environment_package/tracks/") &&
           (name.ends_with(L"/terrain/textures/ws_lightmap.dds.image") ||
            name.ends_with(L"/terrain/textures/world_space_light_map_d.dds.image"));
}

// The engine's primary forward and tone-map draws may use different CBV
// allocations. Match the actual camera values, not those allocation identities.
struct Camera {
    std::array<float, 16> inverse_view{};
    std::array<float, 3> position{};
    bool valid() const
    {
        for (float value : inverse_view)
            if (!std::isfinite(value))
                return false;
        for (float value : position)
            if (!std::isfinite(value))
                return false;
        for (unsigned col = 0; col < 3; ++col) {
            float norm = 0;
            for (unsigned row = 0; row < 3; ++row)
                norm += inverse_view[row * 4 + col] * inverse_view[row * 4 + col];
            if (std::abs(norm - 1.0f) > .03f)
                return false;
        }
        return true;
    }
    bool same_view(const Camera &other) const
    {
        if (!valid() || !other.valid())
            return false;
        for (unsigned i = 0; i < 3; ++i)
            if (std::abs(position[i] - other.position[i]) > .01f)
                return false;
        for (unsigned row = 0; row < 3; ++row)
            for (unsigned col = 0; col < 3; ++col)
                if (std::abs(inverse_view[row * 4 + col] - other.inverse_view[row * 4 + col]) > .001f)
                    return false;
        return true;
    }
};

// CPU submit order is only a reliable execution order within the same queue.
// A lighting resource observed on multiple queues requires synchronization
// evidence that this observer does not currently collect. Withhold it until
// the named resource is replaced, rather than guessing at cross-queue order.
struct ResourceState {
    uintptr_t queue = 0;
    uint32_t state = 0;
    bool known = false, shared = false;
    void observe(uintptr_t submitting_queue, uint32_t next, bool certain)
    {
        if (queue && queue != submitting_queue)
            shared = true;
        if (!queue)
            queue = submitting_queue;
        state = next;
        known = certain;
    }
    bool readable_on(uintptr_t consumer, uint32_t required) const
    {
        return known && !shared && queue == consumer && (state & required) == required;
    }
};

// One primary picture owns its lighting sample. A later forward draw after a
// tone map opens the next picture. Missing/mixed views never inherit a sample.
template <class Source> class Timeline {
public:
    void forward(Source value)
    {
        if (tone_seen_)
            reset();
        if (!source_)
            source_ = std::move(value);
        else if (source_->same_scene(value))
            source_->merge(std::move(value));
        else
            mixed_ = true;
    }
    void unknown_forward()
    {
        if (tone_seen_)
            reset();
        mixed_ = true;
    }
    void tonemap(const Camera &camera, const decltype(std::declval<const Source &>().exposure_identity()) &exposure)
    {
        if (tone_seen_) {
            reset();
            tone_seen_ = true;
            reason_ = "duplicate tone map";
            return;
        }
        tone_seen_ = true;
        if (!source_)
            reason_ = "no qualified forward draw";
        else if (mixed_)
            reason_ = "mixed forward bindings";
        else if (!source_->camera.same_view(camera))
            reason_ = "camera mismatch";
        else if (source_->exposure_identity() != exposure)
            reason_ = "exposure resource mismatch";
        else {
            ready_ = true;
            reason_ = "matched";
        }
    }
    const char *reason() const { return reason_; }
    std::optional<Source> take()
    {
        auto result = ready_ ? std::move(source_) : std::nullopt;
        reset();
        return result;
    }
    void reset()
    {
        source_.reset();
        mixed_ = ready_ = tone_seen_ = false;
        reason_ = "no tone map";
    }

private:
    std::optional<Source> source_;
    bool mixed_ = false, ready_ = false, tone_seen_ = false;
    const char *reason_ = "no tone map";
};

// The groups a shader may read, and the group each resource slot belongs to: volume,
// exposure, sky, point, spot, diffuse cube array, probe records, near sky shadow, baked illumination, specular cube array.
inline constexpr uint32_t VALID_VOLUME = 1, VALID_EXPOSURE = 2, VALID_DIRECT = 4, VALID_PROBES = 8, VALID_SHADOW = 16;
inline constexpr uint32_t VALID_BAKED = 32, VALID_SPECULAR = 64;
inline constexpr uint32_t SLOT_GROUPS[] = {
    VALID_VOLUME, VALID_EXPOSURE, VALID_DIRECT,  VALID_DIRECT, VALID_DIRECT, VALID_PROBES, VALID_PROBES | VALID_SPECULAR,
    VALID_SHADOW, VALID_BAKED,    VALID_SPECULAR};
inline constexpr uint32_t MAX_LIGHTS = 256, MAX_SKY_LIGHTS = 4, MAX_PROBES = 128;

// A qualified forward draw must bind the named exposure used for matching the
// tone map, and either an ambient source or the complete direct-light layout.
// Exposure by itself is also used by unrelated primary-target draws.
template <class Bound> bool qualifies_forward(Bound bound)
{
    return bound(1u) &&
           (bound(8u) || bound(0u) || ((bound(5u) || bound(9u)) && bound(6u)) || (bound(2u) && bound(3u) && bound(4u)));
}

// Select an unambiguous live CPU mapping. Dead mappings cannot shadow a newer
// allocation at a reused address, and two live overlaps are not safe to read.
template <class Mappings> auto find_mapping(const Mappings &mappings, uint64_t address, uint64_t size)
{
    auto result = mappings.end();
    for (auto it = mappings.begin(); it != mappings.end(); ++it) {
        const auto &mapping = it->second;
        if (!mapping.alive() || address < mapping.base)
            continue;
        const auto offset = address - mapping.base;
        if (offset > mapping.bytes || size > mapping.bytes - offset)
            continue;
        if (result != mappings.end())
            return mappings.end();
        result = it;
    }
    return result;
}

// Each resource group has independent readability for the matched scene.
template <class Readable> uint32_t validity(const uint32_t (&lights)[4], uint32_t probes, Readable readable)
{
    uint32_t valid = readable(1u) ? VALID_EXPOSURE : 0;
    if (readable(0u))
        valid |= VALID_VOLUME;
    if (lights[0] <= MAX_LIGHTS && lights[1] <= MAX_LIGHTS && lights[2] <= MAX_SKY_LIGHTS &&
        lights[3] <= MAX_SKY_LIGHTS - lights[2] && readable(2u) && readable(3u) && readable(4u))
        valid |= VALID_DIRECT;
    if (probes <= MAX_PROBES && readable(5u) && readable(6u))
        valid |= VALID_PROBES;
    if (readable(7u))
        valid |= VALID_SHADOW;
    if (readable(8u))
        valid |= VALID_BAKED;
    if (probes <= MAX_PROBES && readable(9u) && readable(6u))
        valid |= VALID_SPECULAR;
    return valid;
}

template <std::size_t N> bool all_finite(const float (&values)[N])
{
    for (float value : values)
        if (!std::isfinite(value))
            return false;
    return true;
}

// A command list's events live until its next Reset. A list that outgrows the bound has lost barriers,
// so it keeps none and the submission invalidates what was known.
inline constexpr std::size_t HISTORY_LIMIT = 8192;
template <class Event, std::size_t Limit = HISTORY_LIMIT> class History {
public:
    void push(Event event)
    {
        if (overflowed_)
            return;
        if (events_.size() >= Limit) {
            overflowed_ = true;
            events_.clear();
            return;
        }
        events_.push_back(std::move(event));
    }
    bool pending() const { return overflowed_ || !events_.empty(); }
    bool overflowed() const { return overflowed_; }
    std::size_t size() const { return events_.size(); }
    auto begin() { return events_.begin(); }
    auto end() { return events_.end(); }

private:
    std::vector<Event> events_;
    bool overflowed_ = false;
};

// D3D12 ranges can use explicit offsets, APPEND, different register spaces,
// and different root tables. Return the exact slot and reject ambiguity.
struct Range {
    unsigned table, offset, first, count, type, space;
};
struct Slot {
    unsigned table, offset;
};
template <class Ranges> inline std::optional<Slot> resolve(const Ranges &ranges, unsigned type, unsigned reg, unsigned space = 0)
{
    std::optional<Slot> result;
    for (const auto &range : ranges) {
        if (range.type != type || range.space != space || reg < range.first || reg - range.first >= range.count)
            continue;
        if (result)
            return {};
        result = Slot{range.table, range.offset + reg - range.first};
    }
    return result;
}

}
