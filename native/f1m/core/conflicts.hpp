#pragma once
#include <cstdint>
#include <filesystem>
#include <functional>
#include <string>

// Mods the std lib can't run beside. While one is there every capability is unavailable: conflicting mod <name>, and
// the launcher shows why. Today that is the community multiplayer mod (F1M24 Online): its UE4SS mod folder, its UI
// modules under project/mods/Multiplayer/ in a pak, or an answer from its loopback server.
namespace f1m {

// The port the community mod's server answers on: F1MP_BRIDGE_PORT when set, else 47624.
uint16_t community_port();
// Whether an HTTP server answers GET /f1mp/hello on 127.0.0.1:port within timeout_ms.
bool http_answers(uint16_t port, int timeout_ms);

struct Conflict {
    // Empty when none was found.
    std::string name;
    std::string where;
};

// The conflicting mod found for the exe in exe_dir and the pak folder paks_dir. `answers` probes a loopback port
// (http_answers in the game; tests pass their own).
Conflict find_conflict(const std::filesystem::path &exe_dir, const std::filesystem::path &paks_dir,
                       const std::function<bool(uint16_t)> &answers, uint16_t port);

// UE4SS in exe_dir: its ue4ss folder with the dwmapi.dll proxy, or UE4SS.dll. It detours UGameEngine::Tick, which rewrites
// the prologue the ue.game_engine_tick row matches, so the core reports it when that row does not resolve. Empty name
// for none.
Conflict find_ue4ss(const std::filesystem::path &exe_dir);

// The reason a capability gives for UE4SS, after "conflicting mod ".
std::string ue4ss_reason();

} // namespace f1m
