#include <atomic>
#include <string>

#include <swofty_f1m/std.hpp>

using namespace swofty::f1m;
using swofty::json::Value;

static std::atomic<int> leader{-1};
static bool log_leader = true;

// On the game thread, a few times a second while a session runs.
static void on_race_tick(const Value &race)
{
    const auto *cars = race["cars"].if_array();
    for (std::size_t i = 0; cars && i < cars->size(); i++) {
        const Value &car = (*cars)[i];
        if (car["position"].as_int() != 1)
            continue;
        const int now = static_cast<int>(car["index"].as_int());
        if (leader.exchange(now) != now && log_leader)
            log("car " + std::to_string(now) + " leads on lap " + std::to_string(car["lap"].as_int()));
    }
}

// The engine calls this function each time the player's view gets a pawn.
static void on_client_restart(ue::Object self, const Value &args)
{
    const ue::Object pawn(static_cast<SwoftyF1mObject>(args["NewPawn"].as_int()));
    log(self.path().value_or("a controller") + " took " + pawn.path().value_or("no pawn"));
}

// main.js calls std.native.call("plugin:example.pit-wall", "leader"). Any thread.
static void on_call(std::string_view method, const Value &, bridge::Reply reply)
{
    if (method != "leader")
        return reply.fail("no method " + std::string(method));
    reply.ok(swofty::json::Object{{"car", leader.load()}});
}

static bool load()
{
    log_leader = settings::toggle("log_leader").value_or(true);
    auto tick = events::on(SWOFTY_F1M_EVENT_RACE_TICK, on_race_tick);
    tick ? void(tick->keep()) : log(std::string("no race ticks: ") + tick.status.reason);

    // Unreal objects are for the game thread, and load is not on it.
    post([] {
        auto hook = ue::after("/Script/Engine.PlayerController:ClientRestart", on_client_restart);
        hook ? void(hook->keep()) : log(std::string("no hook: ") + hook.status.reason);
    });
    return bool(bridge::serve(on_call));
}

SWOFTY_F1M_PLUGIN(load);
