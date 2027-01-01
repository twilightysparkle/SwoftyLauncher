#include "render_check.hpp"

#include <algorithm>
#include <chrono>
#include <cinttypes>
#include <cstdio>

namespace f1m {

namespace {

constexpr uint32_t NOT_READY = ue::RF_CLASS_DEFAULT | ue::RF_ARCHETYPE | ue::RF_NEED_INITIALIZATION | ue::RF_NEED_LOAD |
                               ue::RF_NEED_POST_LOAD | ue::RF_NEED_POST_LOAD_SUBOBJECTS | ue::RF_WILL_BE_LOADED |
                               ue::RF_BEGIN_DESTROYED | ue::RF_FINISH_DESTROYED;

bool ready(uint32_t flags) { return !(flags & NOT_READY) && (!(flags & ue::RF_WAS_LOADED) || (flags & ue::RF_LOAD_COMPLETED)); }

std::string hex(uintptr_t value)
{
    char text[24];
    std::snprintf(text, sizeof text, "0x%" PRIx64, static_cast<uint64_t>(value));
    return text;
}

} // namespace

RenderCheck::RenderCheck(Micros micros) : micros_(std::move(micros))
{
    if (!micros_)
        micros_ = [] {
            return std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now().time_since_epoch())
                .count();
        };
}

bool RenderCheck::start(Platform &p, uintptr_t table, const Log &log)
{
    on_ = false;
    uintptr_t destroy = 0;
    std::array<uint8_t, render_check::DESTROY_OBJECT.size()> code{};
    const char *why = nullptr;
    if (!table)
        why = "the table is not found on this build (Epic 1.10.0 has no address row for it)";
    else if (!p.get(table, &destroy) || !destroy || !p.read(destroy, code.data(), code.size()) ||
             code != render_check::DESTROY_OBJECT)
        why = "what is at the table's address is not the controller's table";
    if (why) {
        log(std::string("render data check: off: ") + why);
        return false;
    }
    table_ = table;
    on_ = true;
    log("render data check: on, table " + hex(table_));
    return true;
}

bool RenderCheck::instanced(Platform &p, const Reflection &r, uintptr_t cls)
{
    uint64_t name = 0;
    if (!cls || !p.get(cls + ue::OBJ_NAME, &name))
        return false;
    auto it = classes_.find(cls);
    if (it != classes_.end() && it->second.first == name)
        return it->second.second;
    const bool is = r.derives_from(cls, "InstancedStaticMeshComponent");
    classes_[cls] = {name, is};
    return is;
}

bool RenderCheck::look(Platform &p, const Reflection &r, int32_t index, uintptr_t object, const Log &log)
{
    if (!instanced(p, r, r.class_of(object)))
        return false;
    uintptr_t controller = 0, value = 0;
    if (!ready(r.object_flags(object)) || (r.item_flags(index) & ue::ITEM_UNREACHABLE) ||
        !p.get(object + render_check::CONTROLLER, &controller) || !controller || !p.get(controller, &value) || value == table_)
        return true;
    uintptr_t again = 0, second = 0;
    if (r.object(index) == object && ready(r.object_flags(object)) && p.get(object + render_check::CONTROLLER, &again) &&
        again == controller && p.get(controller, &second) && second != table_)
        report(r, object, controller, second, log);
    return true;
}

void RenderCheck::report(const Reflection &r, uintptr_t object, uintptr_t controller, uintptr_t found, const Log &log)
{
    std::string name = r.class_name(object) + " " + r.object_name(object);
    for (uintptr_t outer = r.outer_of(object), depth = 0; outer && depth < 3; outer = r.outer_of(outer), depth++)
        name += " in " + r.object_name(outer);
    // Only these two pointers' bytes: what lies around them may hold the player's names or paths.
    std::string bytes;
    for (int i = 0; i < 8; i++) {
        const unsigned expected = (table_ >> (8 * i)) & 0xff, got = (found >> (8 * i)) & 0xff;
        if (expected == got)
            continue;
        char text[32];
        std::snprintf(text, sizeof text, " %d: %02x -> %02x", i, expected, got);
        bytes += text;
    }
    log("render data check: MISMATCH at weekend stage " + std::to_string(stage_.value_or(-1)) + ": " + name + " at " +
        hex(object) + ", controller " + hex(controller) + ", table expected " + hex(table_) + " found " + hex(found) +
        "; bytes that differ (offset: expected -> found):" + bytes + "; not checked again this run");
    on_ = false;
}

void RenderCheck::tick(Platform &p, const Reflection &r, std::optional<int64_t> stage, const Log &log)
{
    if (!on_)
        return;
    if (!stage) {
        stage_.reset();
        known_.clear();
        found_.clear();
        again_ = 0;
        cursor_ = 0;
        return;
    }
    const int64_t begin = micros_();
    if (stage != stage_) {
        stage_ = stage;
        again_ = 0;
        cursor_ = 0;
        next_pass_us_ = 0;
        pass_ticks_ = 0;
        found_.clear();
    }
    int32_t looked = 0;
    const auto spent = [&] { return ++looked % render_check::BATCH == 0 && micros_() - begin >= render_check::BUDGET_US; };
    const auto done = [&] { longest_us_ = std::max(longest_us_, micros_() - begin); };
    while (on_ && again_ < known_.size()) {
        const Found f = known_[again_++];
        if (r.object(f.index) == f.object)
            look(p, r, f.index, f.object, log);
        if (spent())
            return done();
    }
    if (!on_ || begin < next_pass_us_)
        return done();
    const int32_t n = r.count();
    pass_ticks_++;
    while (on_ && cursor_ < n) {
        const int32_t index = cursor_++;
        if (uintptr_t object = r.object(index); object && look(p, r, index, object, log))
            found_.push_back({index, object});
        if (spent())
            return done();
    }
    done();
    if (!on_)
        return;
    if (!first_pass_logged_ && n > 0) {
        first_pass_logged_ = true;
        log("render data check: first pass: " + std::to_string(found_.size()) + " instanced mesh components in " +
            std::to_string(n) + " objects over " + std::to_string(pass_ticks_) + " ticks, longest tick " +
            std::to_string(longest_us_) + " us");
    }
    known_ = std::move(found_);
    found_.clear();
    again_ = known_.size();
    cursor_ = 0;
    pass_ticks_ = 0;
    next_pass_us_ = begin + render_check::PASS_GAP_US;
}

} // namespace f1m
