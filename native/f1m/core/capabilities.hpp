#pragma once
#include <functional>
#include <map>
#include <mutex>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "arm.hpp"
#include "status.hpp"

// The capability table: each capability of std-native 1.0 and its status on this run, from the build gate, the
// conflict check, arm.json and the rows of the core's database (sites.hpp).
namespace f1m {

struct CapabilityDef {
    std::string name;
    // The methods that need the session grant: "-" none, "*" every one, else a comma list.
    std::string session;
    std::vector<std::string> rows;
    // Rows a single method needs on top of the capability's (methods.tsv): {method, rows}.
    std::vector<std::pair<std::string, std::vector<std::string>>> methods;

    bool needs_grant(std::string_view method) const;
    const std::vector<std::string> *method_rows(std::string_view method) const;
};

// Every capability, in the order of native/f1m/re/db/capabilities.tsv.
const std::vector<CapabilityDef> &capability_defs();
const CapabilityDef *capability_def(std::string_view name);

struct TableInputs {
    // Empty for an unknown build.
    std::string build;
    // The exe is not a known file but has a known build's size and PE timestamp: only the file guards may be on.
    bool twin = false;
    // The conflicting mod found, empty for none.
    std::string conflict;
    Arm arm;
    // Why a row did not resolve on this build; empty when it did.
    std::function<std::string(const std::string &row)> row_missing;
    // What the loader did for a capability it applies itself before the game starts (loader_applied): "ok" or
    // "unavailable: <why>". Such a capability is unavailable without an entry.
    std::map<std::string, std::string> loader;
    // Capabilities that stay off whatever the build has, each with why.
    std::map<std::string, std::string> held;
    // Whether an addon may take a capability into use while the game runs (ON_DEMAND in arm.json).
    bool on_demand = false;
};

// The name in arm.json's capabilities that gives every addon the whole API: a capability with code to run on it goes in
// at the first call that needs it.
inline constexpr const char *ON_DEMAND = "api";
// The capability an addon asks for to have this one: itself, or for one that is only reported (race.puppet.laps) the one
// it comes with.
std::string_view armed_with(std::string_view capability);
// The capability whose holder has this one too: career.live for every other way to put a career in, else itself.
std::string_view held_with(std::string_view capability);
// Who may make a call in a multiplayer room besides the room's own addon.
enum class RoomCall {
    refused,
    // Every addon.
    open,
    // An addon that arm.json lists for the capability.
    listed,
    // The page's own core.
    page,
};
// The rule of a room: a call is refused unless it is named here, so a new one is too. Without a capability the method is
// one of the core's.
RoomCall room_call(std::string_view capability, std::string_view method);
// A method outside the grant that drives the career for one addon at a time: the career.flow orders.
bool claims(std::string_view capability, std::string_view method);
// A capability that a call can take into use. The others follow the launcher's files: the guards, the track slots and
// their AI tables, the car looks and the race rules.
bool demandable(std::string_view capability);
// A method that needs the room's grant in a room and that several addons can use side by side without one: the start gate,
// the frame limit and the page's own orders.
bool shared_method(std::string_view method);
// The capability whose code sends `event`, empty for one that needs nothing more than a running core.
std::string_view capability_of_event(std::string_view event);

// A capability the loader applies before the game starts rather than the core (track.slots).
bool loader_applied(std::string_view capability);
// A capability that needs nothing of the running game's reflection or engine tick: the loader's (track.slots), and
// track.guard, which only catches one access violation.
bool standalone(std::string_view capability);
// Whether `arm` armed a capability that needs the running game: any but the standalone ones. Without one the core
// puts no hook in the game, and `game` is unavailable.
bool needs_game(const Arm &arm);
// The capabilities that may be on for an exe that is not a known file (see TableInputs::twin).
bool file_guard(std::string_view capability);
// Why `game` is unavailable when arm.json armed only capabilities the loader applies.
inline constexpr const char *NO_GAME_NEEDED = "no capability that needs the game is armed";

class CapabilityTable {
public:
    CapabilityTable() = default;
    CapabilityTable(const CapabilityTable &other);
    CapabilityTable &operator=(const CapabilityTable &other);
    void compute(const TableInputs &in, const std::vector<CapabilityDef> &defs = capability_defs());
    // Recomputes each capability that is unavailable only because a row of its list did not resolve, once that row
    // does (row_missing says so); one a hook, the arm, the build or the conflict turned off stays off. Answers the
    // capabilities it looked at again, whatever they are now.
    std::vector<std::string> recheck(const TableInputs &in);
    // Whether the capability is in use on this run, or why not.
    Status status(std::string_view name) const;
    std::vector<std::pair<std::string, Status>> all() const;
    // Whether a call may have the capability: in use, or ready to go in at the first call.
    Status offered(std::string_view name) const;
    std::vector<std::pair<std::string, Status>> all_offered() const;
    // Takes an offered capability and those that come with it into use. Answers whether anything changed.
    bool use(std::string_view name);
    // offered() of each: {"<name>": "ok" | "unavailable: <reason>", ...}
    std::string json() const;
    // Turns a capability off on this run, when a hook it needs did not go in.
    void set_unavailable(std::string_view name, const std::string &reason);
    // Gives every capability that is unavailable because of `row` a better reason, once something is known to be why the
    // row never resolves. Answers the capabilities it changed.
    std::vector<std::string> explain_row(std::string_view row, const std::string &reason);

    // Whether a call may run: the capability's status, then the rows the method needs on top of its capability's,
    // then (for a call from JS, `addon` set) whether that addon listed it, then for a session-scoped method whether
    // the session grant covers it.
    Status check_call(std::string_view capability, std::string_view method, const Arm &arm, const std::string *addon,
                      const Grant *grant) const;
    // The same without who calls: the status and the method's rows.
    Status check_ready(std::string_view capability, std::string_view method) const;

private:
    static Status compute_one(const CapabilityDef &d, const TableInputs &in, bool offer);
    static const Status *find(const std::vector<std::pair<std::string, Status>> &in, std::string_view name);

    mutable std::mutex m_;
    std::vector<std::pair<std::string, Status>> statuses_, offered_;
    std::vector<CapabilityDef> defs_;
    std::function<std::string(const std::string &row)> row_missing_;
};

} // namespace f1m
