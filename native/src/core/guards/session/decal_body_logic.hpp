#pragma once

#include <array>
#include <cstddef>
#include <cstdint>

namespace runtime::decal_body {

constexpr uint64_t VEHICLE = 0x10;
constexpr uint64_t STATE = 0xd8;
constexpr uint64_t DEACTIVATE = 0xda;
constexpr uint64_t COMPONENT = 0x8;
constexpr uint64_t COMPONENT_CAR = 0x28;
constexpr uint64_t CAR_MODEL = 0xe0;
constexpr uint64_t LIVERY = 0x12a;
constexpr uint64_t LIST = 0x188;
constexpr uint64_t REQUESTED = 0x1d0;
constexpr uint64_t NAME = 0x1d8;
constexpr uint64_t HANDLE = 0x1e8;
constexpr uint64_t HANDLE_RESOURCE = 0x28;
constexpr uint64_t ACTIVE = 0x80;
constexpr uint64_t PENDING_BEGIN = 0x190;
constexpr uint64_t PENDING_END = 0x198;
constexpr uint64_t CHANGED = 0x1a8;
constexpr uint64_t READY = 0x1a9;
constexpr uint8_t STATE_PART = 3;
constexpr uint8_t STATE_BAKE = 4;
constexpr uint8_t STATE_READY = 9;
constexpr uint64_t WAIT_MS = 10000;
constexpr uint64_t LOOK_MS = 30000;
constexpr uint64_t SKIP_MS = 60000;
constexpr uint32_t TRIES = 3;
constexpr size_t SERVICES = 64;
constexpr size_t NAME_MAX_CHARS = 200;

// Why state 3 does not move on when everything else it waits for is met.
enum class Cause : uint8_t { none, no_handle, no_name, not_loaded, no_entry };

struct Look {
    bool read = false;
    uint8_t state = 0;
    uint64_t list = 0;
    Cause cause = Cause::none;
};

// The game leaves state 3 in the tick its lookup of "body" gives an entry, so a loaded resource it stays with has none.
template <class Read> Look look(Read &read, uint64_t service)
{
    Look out;
    if (!read(service + STATE, out.state))
        return out;
    out.read = true;
    if (out.state != STATE_PART)
        return out;
    uint64_t component = 0, begin = 0, end = 0, handle = 0, value = 0;
    uint8_t deactivate = 0, active = 0, ready = 0, changed = 0;
    if (!read(service + LIST, out.list) || !read(service + HANDLE, handle) || !read(service + DEACTIVATE, deactivate) ||
        !read(service + COMPONENT, component) || !component || !read(component + ACTIVE, active) ||
        !read(component + READY, ready) || !read(component + CHANGED, changed) || !read(component + PENDING_BEGIN, begin) ||
        !read(component + PENDING_END, end))
        return out;
    if (deactivate || !active || !ready || changed || begin != end)
        return out;
    if (!handle) {
        if (read(service + REQUESTED, value))
            out.cause = value ? Cause::no_handle : Cause::no_name;
    } else if (read(handle + HANDLE_RESOURCE, value))
        out.cause = value ? Cause::no_entry : Cause::not_loaded;
    return out;
}

// report only logs: the game is left as it is.
enum class Act : uint8_t { none, retry, skip, resolved, report };

struct Step {
    Act act = Act::none;
    uint32_t tries = 0;
    Cause cause = Cause::none;
    uint32_t waited = 0;
};

// The material's map of bodies: entry is 1 where "body" resolves, 0 where it does not, -1 where that cannot be told.
struct Bodies {
    int entry = -1;
    bool map = false, counted = false;
    uint32_t slots = 0, used = 0;
};

class Tracker {
public:
    // held: the front end's scene change is pending, outside a running session. A car with no body entry is looked up
    // once more after LOOK_MS of that and goes on after SKIP_MS of it.
    Step step(uint64_t service, const Look &look, uint64_t now, bool held = false)
    {
        if (!look.read)
            return {};
        Entry *e = find(service);
        if (look.state != STATE_PART) {
            Step out;
            if (e && (e->tries || e->looked) && look.state == STATE_BAKE)
                out = {Act::resolved, e->tries + e->looked, Cause::none};
            if (e)
                *e = {};
            return out;
        }
        if (e && e->list != look.list) {
            *e = {};
            e = nullptr;
        }
        if (!e) {
            if (look.cause != Cause::none)
                take() = {service, look.list, now, now, held && look.cause == Cause::no_entry ? now : 0, 0, look.cause, 0, false};
            return {};
        }
        e->seen = now;
        if (!held || look.cause != Cause::no_entry)
            e->held = 0;
        else if (!e->held)
            e->held = now;
        if (look.cause == Cause::none) {
            e->since = 0;
            return {};
        }
        if (!e->since || e->cause != look.cause) {
            e->since = now;
            e->cause = look.cause;
            return {};
        }
        if (e->held && !e->looked && now - e->held >= LOOK_MS) {
            e->looked = true;
            return {Act::retry, 1, look.cause, uint32_t((now - e->held) / 1000)};
        }
        if (e->held && e->looked && now - e->held >= SKIP_MS) {
            const Step out{Act::skip, 1, look.cause, uint32_t((now - e->held) / 1000)};
            *e = {};
            return out;
        }
        if (now - e->since < WAIT_MS)
            return {};
        if (look.cause != Cause::no_handle) {
            const uint8_t bit = uint8_t(1u << unsigned(look.cause));
            if (e->told & bit)
                return {};
            e->told |= bit;
            return {Act::report, e->tries, look.cause};
        }
        if (e->tries < TRIES) {
            e->since = now;
            return {Act::retry, ++e->tries, look.cause};
        }
        const Step out{Act::skip, e->tries, look.cause};
        *e = {};
        return out;
    }

    bool idle() const
    {
        for (const Entry &e : entries_)
            if (e.service)
                return false;
        return true;
    }

private:
    struct Entry {
        uint64_t service = 0, list = 0, since = 0, seen = 0, held = 0;
        uint32_t tries = 0;
        Cause cause = Cause::none;
        uint8_t told = 0;
        bool looked = false;
    };

    Entry *find(uint64_t service)
    {
        for (Entry &e : entries_)
            if (e.service == service)
                return &e;
        return nullptr;
    }

    Entry &take()
    {
        Entry *oldest = &entries_[0];
        for (Entry &e : entries_) {
            if (!e.service)
                return e;
            if (e.seen < oldest->seen)
                oldest = &e;
        }
        return *oldest;
    }

    std::array<Entry, SERVICES> entries_{};
};

// A game string for the log: printable ASCII as it is, '?' for anything else.
template <class Read> void text(Read &read, uint64_t at, char (&out)[NAME_MAX_CHARS])
{
    auto unread = [&] {
        constexpr char words[] = "(not read)";
        for (size_t i = 0; i < sizeof words; i++)
            out[i] = words[i];
    };
    if (!at)
        return unread();
    for (size_t i = 0; i + 1 < NAME_MAX_CHARS; i++) {
        char c = 0;
        if (!read(at + i, c))
            return unread();
        out[i] = !c || (c >= 0x20 && c < 0x7f && c != '\'') ? c : '?';
        if (!c)
            return;
    }
    out[NAME_MAX_CHARS - 1] = 0;
}

template <class Read> void material(Read &read, uint64_t service, char (&out)[NAME_MAX_CHARS])
{
    uint64_t at = 0;
    if (!read(service + NAME, at))
        at = 0;
    text(read, at, out);
}

// The car model's name the game builds the material's name from.
template <class Read> void model(Read &read, uint64_t service, char (&out)[NAME_MAX_CHARS])
{
    uint64_t component = 0, car = 0, at = 0;
    if (!read(service + COMPONENT, component) || !component || !read(component + COMPONENT_CAR, car) || !car ||
        !read(car + CAR_MODEL, at))
        at = 0;
    text(read, at, out);
}

struct Handle {
    uint64_t handle = 0, resource = 0;
};

template <class Read> Handle handle(Read &read, uint64_t service)
{
    Handle out;
    if (read(service + HANDLE, out.handle) && out.handle)
        read(out.handle + HANDLE_RESOURCE, out.resource);
    return out;
}

}
