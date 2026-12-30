#pragma once

#include <cstddef>
#include <cstdint>
#include <initializer_list>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace runtime::era {

// One log line per replay load (diagnostic): a crash report alone does not say which file was opened, whether it came
// through the full load the replay checks hang on, or what it held. The line is written when the session first applies a
// recorded state, or at once for a full load the game failed. Not thread safe.

// A replay's file name can hold a player's name (the Theatre lets a replay be renamed, and no naming pattern of the game
// is proven), and Send Logs does not redact it. So only its length is logged, and its extension when it is a known one.
inline std::string replay_file_shape(const std::string &path)
{
    const size_t cut = path.find_last_of("\\/");
    const std::string name = path.substr(cut == std::string::npos ? 0 : cut + 1);
    if (name.empty())
        return "unknown";
    size_t chars = 0;
    for (char c : name)
        chars += (static_cast<unsigned char>(c) & 0xc0) != 0x80;
    std::string extension;
    const size_t dot = name.find_last_of('.');
    if (dot != std::string::npos)
        for (char c : name.substr(dot + 1))
            extension += c >= 'A' && c <= 'Z' ? char(c - 'A' + 'a') : c;
    bool known = false;
    for (const char *e : {"frr", "frp", "rpl", "rep", "replay", "sav", "bin", "dat"})
        known = known || extension == e;
    return "(extension " + (known ? "." + extension : std::string(dot == std::string::npos ? "none" : "other")) + ", " +
           std::to_string(chars) + " characters)";
}

// What a game flow state's step (1 entering, 2 updating, 3 exiting) is to the note. Its own decision: the session
// trace takes fewer steps (trace_flow), and updating StateSession is not one of them.
enum class NoteStep { none, session_load, session_started };

inline NoteStep note_step(std::string_view state, int to)
{
    if (state == "StateLoadSession" && to == 1)
        return NoteStep::session_load;
    if (state == "StateSession" && to == 2)
        return NoteStep::session_started;
    return NoteStep::none;
}

struct ReplayLoadNote {
    std::string file, header_file;
    bool full = false, theatre = false, pending = false;
    int result = 0, header_result = 0, track = -1;
    int64_t cars = -1;
    std::vector<uint16_t> teams;

    void route(bool to_theatre)
    {
        theatre = to_theatre;
        full = false;
        header_file.clear();
    }

    // A call of the game's replay load. The line of a full load that failed, since no session follows it.
    std::optional<std::string> loaded(const std::string &path, bool whole, int code)
    {
        if (!whole) {
            header_file = replay_file_shape(path);
            header_result = code;
            return std::nullopt;
        }
        file = replay_file_shape(path);
        full = true;
        result = code;
        if (!code)
            return std::nullopt;
        track = -1, cars = -1, teams.clear(), pending = false;
        std::string out = line(-1);
        full = false;
        return out;
    }

    // StateLoadSession Entering: the manager's session entrants, a replay's once it has been read.
    void session(int stat_id, int64_t entrants, std::vector<uint16_t> ids)
    {
        track = stat_id;
        cars = entrants;
        teams = std::move(ids);
        pending = true;
    }

    // StateSession updating. A session no replay load led to writes no line, so its flashbacks and instant replays stop
    // asking. One with no vehicles stays: a replay may have come some other way.
    void started(int64_t session_vehicles)
    {
        if (!full && !theatre && session_vehicles != 0)
            pending = false;
    }

    // A recorded state is about to be applied. `no_cars`: the replay holds car records and the session has none.
    std::optional<std::string> read_start(int64_t session_vehicles, bool no_cars)
    {
        if (!pending || !(full || theatre || no_cars))
            return std::nullopt;
        std::string out = line(session_vehicles);
        pending = false;
        full = false;
        return out;
    }

private:
    std::string line(int64_t session_vehicles) const
    {
        auto number = [](int64_t n) { return n < 0 ? std::string("-") : std::to_string(n); };
        std::string ids;
        for (uint16_t id : teams)
            ids += (ids.empty() ? "" : ",") + std::to_string(id);
        const std::string name = full                  ? file
                                 : header_file.empty() ? std::string("unknown")
                                                       : "unknown (last header read: " + header_file + ", result " +
                                                             std::to_string(header_result) + ")";
        // A Theatre replay's weekend can be a loaded career's, not the file's.
        const int shown_track = full || theatre ? -1 : track;
        return std::string("[replay] load: file ") + name + ", full-load hook " + (full ? "passed" : "not passed") + ", result " +
               (full ? std::to_string(result) : "-") + ", track stat id " + number(shown_track) + ", cars " + number(cars) +
               ", teams " + (ids.empty() ? "-" : ids) + ", session vehicles " + number(session_vehicles);
    }
};

}
