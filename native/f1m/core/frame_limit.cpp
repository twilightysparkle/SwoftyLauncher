#include "frame_limit.hpp"

#include <cstdio>
#include <cstring>
#include <optional>
#include <vector>

namespace f1m {

namespace {

constexpr const char *LIBRARY = "KismetSystemLibrary", *VARIABLE = "t.MaxFPS";
constexpr uint32_t STRING_SIZE = 16, MAX_PARAMS = 256;

// Every digit of a float, so that what is put back reads as the same number.
std::string number(float v, int digits = 9)
{
    char text[32];
    std::snprintf(text, sizeof text, "%.*g", digits, static_cast<double>(v));
    return text;
}

std::string shown(float v) { return v > 0 ? number(v, 6) : std::string("no limit"); }

// An FString in `params` at `offset` over `text`, which outlives the call.
void put_string(std::vector<uint8_t> &params, uint32_t offset, const std::u16string &text)
{
    uint64_t data = reinterpret_cast<uintptr_t>(text.data());
    int32_t num = static_cast<int32_t>(text.size()) + 1;
    std::memcpy(params.data() + offset, &data, 8);
    std::memcpy(params.data() + offset + 8, &num, 4);
    std::memcpy(params.data() + offset + 12, &num, 4);
}

// Zeroed parameters for `function`, empty when its size does not read or is no size for them.
std::vector<uint8_t> params_of(Platform &p, uintptr_t function)
{
    uint32_t total = 0;
    if (!p.get(function + ue::STRUCT_PROPS_SIZE, &total) || total < STRING_SIZE || total > MAX_PARAMS)
        return {};
    return std::vector<uint8_t>(total, 0);
}

bool fits(const std::optional<Property> &prop, uint32_t size, const std::vector<uint8_t> &params)
{
    return prop && prop->size == size && prop->offset <= params.size() && params.size() - prop->offset >= size;
}

} // namespace

void FrameLimit::ask(uint64_t conn, int64_t now)
{
    conn_ = conn;
    until_ms_ = now + LEASE_MS;
}

void FrameLimit::closed(uint64_t conn)
{
    if (conn && conn_ == conn)
        drop();
}

bool FrameLimit::find(const Reflection &r)
{
    if (!library_)
        library_ = r.find_object(LIBRARY, "Default__KismetSystemLibrary");
    if (!execute_)
        execute_ = r.find_function(LIBRARY, "ExecuteConsoleCommand");
    if (!value_of_)
        value_of_ = r.find_function(LIBRARY, "GetConsoleVariableFloatValue");
    return library_ && execute_ && value_of_;
}

bool FrameLimit::read(Platform &p, const Reflection &r, uintptr_t process_event, float *value) const
{
    auto params = params_of(p, value_of_);
    auto name = r.find_property(value_of_, "VariableName"), result = r.find_property(value_of_, "ReturnValue");
    if (!fits(name, STRING_SIZE, params) || !fits(result, 4, params))
        return false;
    const std::string ascii = VARIABLE;
    const std::u16string text(ascii.begin(), ascii.end());
    put_string(params, name->offset, text);
    uintptr_t ret = 0;
    if (!p.call(process_event, library_, value_of_, reinterpret_cast<uintptr_t>(params.data()), &ret))
        return false;
    std::memcpy(value, params.data() + result->offset, 4);
    return true;
}

bool FrameLimit::write(Platform &p, const Reflection &r, uintptr_t process_event, uintptr_t world, float value) const
{
    auto params = params_of(p, execute_);
    auto context = r.find_property(execute_, "WorldContextObject"), command = r.find_property(execute_, "Command");
    if (!fits(context, 8, params) || !fits(command, STRING_SIZE, params))
        return false;
    const std::string ascii = std::string(VARIABLE) + " " + number(value);
    const std::u16string text(ascii.begin(), ascii.end());
    std::memcpy(params.data() + context->offset, &world, 8);
    put_string(params, command->offset, text);
    uintptr_t ret = 0;
    float now = -1;
    return p.call(process_event, library_, execute_, reinterpret_cast<uintptr_t>(params.data()), &ret) &&
           read(p, r, process_event, &now) && now == value;
}

// "" once the limit is in or the player's own is as low, else why not.
std::string FrameLimit::start(Platform &p, const Reflection &r, uintptr_t process_event, uintptr_t world)
{
    if (!find(r)) {
        missing_ = true;
        return "the engine's console functions are not in the object array";
    }
    // Once a command went out, what reads now may be ours.
    if (!sent_) {
        if (!read(p, r, process_event, &before_))
            return "the engine's frame limit does not read";
        if (before_ > 0 && before_ <= LIMIT)
            return {};
    }
    sent_ = true;
    return write(p, r, process_event, world, LIMIT) ? std::string() : "the engine did not take the frame limit";
}

void FrameLimit::tick(Platform &p, const Reflection &r, uintptr_t process_event, uintptr_t world, int64_t now, const Log &log)
{
    if (!due(now) || !world)
        return;
    auto say = [&](const std::string &line) {
        if (log)
            log("frame limit: " + line);
    };
    next_ms_ = now + RETRY_MS;
    if (wanted(now)) {
        std::string why = start(p, r, process_event, world);
        on_ = why.empty();
        if (on_)
            next_ms_ = 0;
        if (!on_) {
            if (!refused_)
                say("not set while the room waits: " + why);
            refused_ = true;
        } else if (sent_) {
            say(shown(LIMIT) + " while the room waits, " + shown(before_) + " before");
        } else {
            say("the player's own is " + shown(before_) + ", left as it is while the room waits");
        }
        return;
    }
    if (sent_) {
        float value = 0;
        if (read(p, r, process_event, &value) && value != LIMIT) {
            if (value != before_)
                say("the wait is over; something else set " + shown(value) + ", which stays");
        } else if (write(p, r, process_event, world, before_)) {
            say("the wait is over, back to " + shown(before_));
        } else {
            if (!stuck_)
                say("the wait is over, and the engine did not take " + shown(before_) + " back yet; trying on");
            stuck_ = true;
            return;
        }
    }
    on_ = refused_ = missing_ = sent_ = stuck_ = false;
    next_ms_ = 0;
}

} // namespace f1m
