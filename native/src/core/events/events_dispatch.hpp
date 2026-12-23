#pragma once
#include <atomic>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <string>
#include <utility>
#include <vector>

#include "swofty_api.h"

namespace runtime::ev {

inline const char *const EVENT_NAMES[] = {SWOFTY_EVENT_SESSION_START,
                                          SWOFTY_EVENT_SESSION_END,
                                          SWOFTY_EVENT_RACE_START,
                                          SWOFTY_EVENT_LAP,
                                          SWOFTY_EVENT_SESSION_UNLOAD,
                                          SWOFTY_EVENT_GARAGE_PARKED_CAR,
                                          SWOFTY_EVENT_FLAG,
                                          SWOFTY_EVENT_STATE,
                                          SWOFTY_EVENT_SCREEN,
                                          SWOFTY_EVENT_PAUSE,
                                          SWOFTY_EVENT_RESUME,
                                          SWOFTY_EVENT_RESULTS,
                                          SWOFTY_EVENT_FLOW_STATE,
                                          SWOFTY_EVENT_CAREER_LOADED,
                                          SWOFTY_EVENT_CAREER_UNLOADED,
                                          SWOFTY_EVENT_CAREER_HUB,
                                          SWOFTY_EVENT_CAREER_STARTING,
                                          SWOFTY_EVENT_CAREER_CONTENT_PRESSED,
                                          SWOFTY_EVENT_TELEMETRY_OVERTAKE,
                                          SWOFTY_EVENT_TELEMETRY_COLLISION,
                                          SWOFTY_EVENT_TELEMETRY_RETIREMENT,
                                          SWOFTY_EVENT_ADDON_ACTION};

inline const char *canonical(const char *name)
{
    if (!name)
        return nullptr;
    for (auto n : EVENT_NAMES)
        if (!std::strcmp(n, name))
            return n;
    return nullptr;
}

// pending until the core's events setup runs, then live when the flow tick is hooked or failed
// when it is not. Registrations are accepted in every phase except on_frame once failed.
enum class Phase { pending, live, failed };

struct Queued {
    uint32_t token;
    uint64_t owner;
    const char *name;
};

struct Sub {
    uint32_t token;
    uint64_t owner;
    const char *name;
    SwoftyEventFn event_fn;
    SwoftyFrameFn frame_fn;
    void *user;
    uint32_t probe;
    std::string action_owner;
};

struct PendingAction {
    std::string addon, id;
    bool in_session;
    std::vector<uint32_t> tokens;
};

struct NoProfile {
    explicit NoProfile(uint32_t) {}
};

// Holds the addon subscriptions and turns flow-thread hook calls into callbacks. The clock is a
// monotonic seconds value supplied by the caller (the engine hooks read it; the tests inject it),
// so the dt and the "seconds since attach" time are reproducible without the game. Every entry
// point is thread-safe; callbacks run outside the lock so a handler may subscribe or unsubscribe
// from inside another callback without deadlocking. A registration made while pending is held like
// any other and delivered as soon as the hooks call tick() or fire(); queued reports that case.
// Each callback runs inside a Profile scope built from the probe id set with set_probe.
template <class Profile = NoProfile> class Dispatcher {
public:
    bool garage_listened() const { return garage_subs_.load(std::memory_order_relaxed) != 0; }

    int subscribe(uint64_t owner, const char *name, SwoftyEventFn fn, void *user, uint32_t *token, bool *queued = nullptr,
                  const std::string &addon = {})
    {
        const char *canon = canonical(name);
        if (!canon || !fn)
            return SWOFTY_ASSET_INVALID;
        bool action = !std::strcmp(canon, SWOFTY_EVENT_ADDON_ACTION);
        if (action && addon.empty())
            return SWOFTY_ASSET_INVALID;
        std::lock_guard<std::mutex> g(lock_);
        if (action && phase_ == Phase::failed)
            return SWOFTY_ASSET_UNAVAILABLE;
        uint32_t t = ++next_;
        subs_.push_back({t, owner, canon, fn, nullptr, user, 0, action ? addon : std::string{}});
        if (!std::strcmp(canon, SWOFTY_EVENT_GARAGE_PARKED_CAR))
            ++garage_subs_;
        if (token)
            *token = t;
        if (queued)
            *queued = phase_ == Phase::pending;
        return SWOFTY_ASSET_OK;
    }

    int on_frame(uint64_t owner, SwoftyFrameFn fn, void *user, uint32_t *token, bool *queued = nullptr)
    {
        if (!fn)
            return SWOFTY_ASSET_INVALID;
        std::lock_guard<std::mutex> g(lock_);
        if (phase_ == Phase::failed)
            return SWOFTY_ASSET_UNAVAILABLE;
        uint32_t t = ++next_;
        subs_.push_back({t, owner, nullptr, nullptr, fn, user, 0, {}});
        if (token)
            *token = t;
        if (queued)
            *queued = phase_ == Phase::pending;
        return SWOFTY_ASSET_OK;
    }

    // Ends the pending phase: live when the flow tick is hooked, failed when it is not. Returns the
    // registrations made while pending that are still held, in registration order, so the caller
    // can report them. A second call changes nothing and returns nothing.
    std::vector<Queued> arm(bool frame_tick)
    {
        std::lock_guard<std::mutex> g(lock_);
        std::vector<Queued> out;
        if (phase_ != Phase::pending)
            return out;
        phase_ = frame_tick ? Phase::live : Phase::failed;
        for (auto &s : subs_)
            out.push_back({s.token, s.owner, s.name});
        return out;
    }

    Phase phase()
    {
        std::lock_guard<std::mutex> g(lock_);
        return phase_;
    }

    void set_probe(uint32_t token, uint32_t probe)
    {
        std::lock_guard<std::mutex> g(lock_);
        for (auto &s : subs_)
            if (s.token == token)
                s.probe = probe;
    }

    int unsubscribe(uint32_t token)
    {
        std::lock_guard<std::mutex> g(lock_);
        for (size_t i = 0; i < subs_.size(); i++)
            if (subs_[i].token == token) {
                remove_at(i);
                return SWOFTY_ASSET_OK;
            }
        return SWOFTY_ASSET_INVALID;
    }

    size_t drop_owner(uint64_t owner)
    {
        std::lock_guard<std::mutex> g(lock_);
        size_t before = subs_.size();
        for (size_t i = subs_.size(); i-- > 0;)
            if (subs_[i].owner == owner)
                remove_at(i);
        return before - subs_.size();
    }

    // Snapshot registration tokens, never callback pointers. A replacement plugin cannot inherit a pending click.
    bool queue_action(const std::string &addon, const std::string &id, bool in_session)
    {
        std::lock_guard<std::mutex> g(lock_);
        if (phase_ != Phase::live || addon.empty() || id.empty() || actions_.size() >= 16)
            return false;
        PendingAction item{addon, id, in_session, {}};
        for (auto &s : subs_)
            if (s.action_owner == addon)
                item.tokens.push_back(s.token);
        if (item.tokens.empty())
            return false;
        actions_.push_back(std::move(item));
        return true;
    }

    // Fire a named lifecycle event. now is the current monotonic clock reading in seconds.
    size_t fire(const char *name, int64_t a, int64_t b, const void *data, double now)
    {
        const char *canon = canonical(name);
        if (!canon || !std::strcmp(canon, SWOFTY_EVENT_ADDON_ACTION))
            return 0;
        struct Call {
            SwoftyEventFn fn;
            void *user;
            uint32_t probe;
        };
        std::vector<Call> calls;
        SwoftyEvent ev{};
        {
            std::lock_guard<std::mutex> g(lock_);
            if (origin_ < 0)
                origin_ = now;
            ev.name = canon;
            ev.frame = frame_;
            ev.time = now - origin_;
            ev.a = a;
            ev.b = b;
            ev.data = data;
            for (auto &s : subs_)
                if (s.name == canon)
                    calls.push_back({s.event_fn, s.user, s.probe});
        }
        for (auto &c : calls) {
            Profile p(c.probe);
            c.fn(&ev, c.user);
        }
        return calls.size();
    }

    // Advance one flow-state-machine frame. Returns the dt handed to the frame callbacks.
    double tick(double now)
    {
        struct Call {
            SwoftyFrameFn fn;
            void *user;
            uint32_t probe;
        };
        std::vector<Call> calls;
        double dt;
        std::vector<PendingAction> actions;
        SwoftyEvent event{};
        {
            std::lock_guard<std::mutex> g(lock_);
            if (origin_ < 0)
                origin_ = now;
            dt = last_ < 0 ? 0.0 : now - last_;
            if (dt < 0)
                dt = 0.0;
            last_ = now;
            ++frame_;
            if (!actions_.empty()) {
                actions.swap(actions_);
                event.name = SWOFTY_EVENT_ADDON_ACTION;
                event.frame = frame_;
                event.time = now - origin_;
            }
            for (auto &s : subs_)
                if (s.frame_fn)
                    calls.push_back({s.frame_fn, s.user, s.probe});
        }
        for (auto &c : calls) {
            Profile p(c.probe);
            c.fn(dt, c.user);
        }
        for (const auto &action : actions)
            deliver_action(action, event);
        return dt;
    }

    size_t count()
    {
        std::lock_guard<std::mutex> g(lock_);
        return subs_.size();
    }

    uint64_t frame()
    {
        std::lock_guard<std::mutex> g(lock_);
        return frame_;
    }

private:
    void deliver_action(const PendingAction &action, SwoftyEvent event)
    {
        SwoftyAddonAction data{sizeof(SwoftyAddonAction), action.addon.c_str(), action.id.c_str(), action.in_session ? 1u : 0u};
        event.data = &data;
        for (uint32_t token : action.tokens) {
            Sub call{};
            {
                std::lock_guard<std::mutex> g(lock_);
                for (auto &s : subs_)
                    if (s.token == token && s.action_owner == action.addon) {
                        call = s;
                        break;
                    }
            }
            if (call.event_fn) {
                Profile p(call.probe);
                call.event_fn(&event, call.user);
            }
        }
    }

    void remove_at(size_t i)
    {
        if (subs_[i].name && !std::strcmp(subs_[i].name, SWOFTY_EVENT_GARAGE_PARKED_CAR))
            --garage_subs_;
        subs_.erase(subs_.begin() + i);
    }
    std::atomic<unsigned> garage_subs_{};
    std::mutex lock_;
    std::vector<Sub> subs_;
    std::vector<PendingAction> actions_;
    Phase phase_ = Phase::pending;
    uint32_t next_ = 0;
    uint64_t frame_ = 0;
    double last_ = -1;
    double origin_ = -1;
};

}
