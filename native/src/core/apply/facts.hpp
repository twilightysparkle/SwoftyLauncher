#pragma once

#include <cstdint>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

// The context facts the apply moments read from the game, as pure mappings the host tests cover.
//
// Mode: the current game mode's row label (game_modes.<ModeChampionship|ModeTimeTrial|GameMode>_N
// _metadata_, held as a char * at +0x278 of the mode object GameModeContext +0x88 points at) maps to
// an events::Mode name. A label not listed is unknown, never grand_prix; career_<n>_online is an online career.
//
// Session: the game's session id (championship::Session +0x08; the enum of docs/std/systems/
// sessions.md, 1..18) maps to a SessionType and the session's own name. A weekend that holds a sprint
// shootout runs its sprint as race id 15 and the grand prix as race_2.
//
// Track: a weekend's track stat id maps to the track record carrying that stat_id, else
// game/<tracks.Track_N label>.

namespace swofty_core::apply::facts {

inline std::string mode_of(std::string_view game_mode)
{
    static const std::pair<std::string_view, std::string_view> exact[] = {
        {"time_trial", "time_trial"},      {"solo_testing", "time_trial"},
        {"grand_prix_23", "grand_prix"},   {"grand_prix_splitscreen", "split_screen"},
        {"story_mode", "story"},           {"story_mode_zenith", "story"},
        {"event_mode", "f1_world"},        {"championships", "f1_world"},
        {"rewind_event_mode", "f1_world"}, {"F1CG_solo_battles", "f1_world"},
    };
    for (auto &[label, mode] : exact)
        if (game_mode == label)
            return std::string(mode);
    auto starts = [&](std::string_view p) { return game_mode.substr(0, p.size()) == p; };
    auto ends = [&](std::string_view s) {
        return game_mode.size() >= s.size() && game_mode.substr(game_mode.size() - s.size()) == s;
    };
    if (ends("_online")) {
        std::string_view year = game_mode.size() > 14 ? game_mode.substr(7, game_mode.size() - 14) : std::string_view();
        bool digits = !year.empty() && year.find_first_not_of("0123456789") == std::string_view::npos;
        return starts("career_") && digits ? "online_career" : "unknown";
    }
    if (starts("my_team_career_"))
        return "my_team";
    if (starts("driver_career_") || (starts("career_") && game_mode.size() == 9))
        return "driver_career";
    return "unknown";
}

// The mode the era picker's session load (boxes/picker: the career season rules, the front end leave, the career's
// list and the list a session follows) runs `mode` as. An online career in a room whose addon set is known (room_set)
// runs as a Driver Career: both games of the room run that set and the same career, keyed by its shared id, so each
// makes the same choice. Any other mode, an online career outside such a room among them, runs as itself.
inline std::string box_mode(std::string_view mode, bool room_set)
{
    return mode == "online_career" && room_set ? std::string("driver_career") : std::string(mode);
}

// What kind of game mode the game is in, from a read of the current mode (GameModeContext +0x88): no context read, no
// mode object or a label that is not listed is unknown, so a hook or a poll that depends on it keeps running.
enum class ModeKind : int { unknown, time_trial, career, other };

inline ModeKind mode_kind(bool context, bool holder, std::string_view mode)
{
    if (!context || !holder || mode.empty() || mode == "unknown")
        return ModeKind::unknown;
    if (mode == "time_trial")
        return ModeKind::time_trial;
    if (mode == "my_team" || mode == "driver_career" || mode == "online_career")
        return ModeKind::career;
    if (mode == "grand_prix" || mode == "split_screen" || mode == "story" || mode == "f1_world")
        return ModeKind::other;
    return ModeKind::unknown;
}

inline const char *mode_kind_name(ModeKind k)
{
    return k == ModeKind::time_trial ? "Time Trial"
           : k == ModeKind::career   ? "career"
           : k == ModeKind::other    ? "another game mode"
                                     : "unknown";
}

struct Session {
    std::string type, session;
};

inline bool sprint_weekend(const std::vector<uint32_t> &ids)
{
    for (uint32_t id : ids)
        if (id >= 10 && id <= 14)
            return true;
    return false;
}

inline Session session_of(uint32_t id, bool sprint)
{
    static const char *const names[] = {"",
                                        "practice_1",
                                        "practice_2",
                                        "practice_3",
                                        "practice_short",
                                        "qualifying_1",
                                        "qualifying_2",
                                        "qualifying_3",
                                        "qualifying_short",
                                        "qualifying_one_shot",
                                        "sprint_shootout_1",
                                        "sprint_shootout_2",
                                        "sprint_shootout_3",
                                        "sprint_shootout_short",
                                        "sprint_shootout_one_shot",
                                        "race",
                                        "race_2",
                                        "race_3",
                                        "time_trial"};
    if (id == 0 || id > 18)
        return {};
    Session s{"", names[id]};
    if (id <= 4)
        s.type = "practice";
    else if (id <= 14)
        s.type = "qualifying";
    else if (id == 15 && sprint)
        s = {"sprint", "sprint"};
    else if (id <= 17)
        s.type = "race";
    else
        s.type = "time_trial";
    return s;
}

// The session a championship weekend's current session index names. The game moves the index off a session only once
// that session is complete, and leaves it on the last one when the weekend ends, so a complete current session is one
// that already ran: the session that loads or starts is not known from the weekend.
inline Session current_session(uint32_t id, bool sprint, bool complete) { return complete ? Session{} : session_of(id, sprint); }

// What a session start does. A start through StateLoadSession, or one with no session loaded through it, loads the
// session and runs its appliers. The game starts every later session of a loaded weekend (and a restart) without
// another StateLoadSession: those take the weekend's current session as the session's facts and run no applier.
enum class SessionStart { load, facts };

inline SessionStart session_start(bool from_flow, bool in_session, bool loaded_from_flow)
{
    return !from_flow && in_session && loaded_from_flow ? SessionStart::facts : SessionStart::load;
}

struct TrackRecord {
    std::string id;
    int64_t stat_id = -1;
};

inline std::string track_of(int stat_id, const std::string &label, const std::vector<TrackRecord> &records)
{
    if (stat_id < 0 || stat_id >= 0xff)
        return {};
    std::string found;
    for (auto &r : records)
        if (r.stat_id == stat_id && (found.empty() || r.id.rfind("game/", 0) != 0))
            found = r.id;
    if (!found.empty())
        return found;
    return label.empty() ? std::string() : "game/" + label;
}

inline std::string line(const std::string &mode, const std::string &type, const std::string &session, const std::string &track)
{
    std::string s = "[apply] facts: mode " + (mode.empty() ? std::string("unknown") : mode) + ", session " +
                    (type.empty() ? std::string("none") : type);
    if (!session.empty() && session != type)
        s += " (" + session + ")";
    return s + ", track " + (track.empty() ? std::string("none") : track);
}

}
