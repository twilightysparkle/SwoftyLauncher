#pragma once
#include <cstdint>
#include <functional>
#include <set>
#include <string>
#include <string_view>

#include <swofty/json.hpp>

// Online careers: careers of an online career mode (facts::mode_of: career_<n>_online), and the career of a room. Both
// games of a room key the room's career by the id the room gives it (its shared id), <data group>.online:<shared id>,
// not by the local save slot, which differs per game and changes at the first save. A game is in a career room from its
// direct start request (a room start with mode career) or from the session plugin's online_career call, whatever
// started the game. A room's game holds career.loaded until it is in the room's career: the game names the career
// (online_career_slot, the session plugin), or it reaches Team HQ. A new career that reaches Team HQ before the game
// names it runs under a provisional online id, re-keyed to the shared id when the game names it; so is an online
// career loaded before the game was in the room. An online career outside a room keeps its save slot id.
// online_career.cpp feeds the gate; this header has no game calls.

namespace career::online {

enum class Role : uint8_t { none, host, joiner };

inline const char *role_name(Role r) { return r == Role::host ? "host" : r == Role::joiner ? "joiner" : "none"; }

struct Boot {
    bool room = false, career = false;
    Role role = Role::none;
    std::string shared, code;
};

inline bool shared_id_ok(std::string_view id)
{
    if (id.empty() || id.size() > 64)
        return false;
    for (unsigned char c : id)
        if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '_' || c == '-'))
            return false;
    return true;
}

// The direct start request (SWOFTY_DIRECT_START, or swofty\direct_start.json): {"target": "room", "role": "host" or
// "join", "mode": "career", "career_id", "room"}. A bare target in the variable names no role.
inline Boot boot_of(const std::string &env, const std::string &file_text)
{
    Boot b;
    if (!env.empty() && env[0] != '@') {
        b.room = env == "room";
        return b;
    }
    if (file_text.empty())
        return b;
    swofty::json::Error e;
    swofty::json::Value v = swofty::json::parse(file_text, &e);
    if (!e.ok() || !v.is_object() || v["target"].as_string() != "room")
        return b;
    b.room = true;
    b.career = v["mode"].as_string() == "career";
    std::string_view role = v["role"].as_string();
    b.role = role == "host" ? Role::host : role == "join" ? Role::joiner : Role::none;
    const swofty::json::Value &id = v["career_id"];
    std::string shared = id.is_int() ? std::to_string(id.as_int()) : std::string(id.as_string());
    if (b.career && shared_id_ok(shared))
        b.shared = shared;
    std::string_view code = v["room"].as_string();
    if (code.size() <= 32)
        b.code = std::string(code);
    return b;
}

inline std::string career_id(std::string_view data_group, std::string_view shared)
{
    return (data_group.empty() ? std::string() : std::string(data_group) + ".") + "online:" + std::string(shared);
}

inline bool is_online_id(std::string_view id)
{
    size_t cut = id.rfind(':');
    if (cut == std::string_view::npos)
        return false;
    std::string_view mode = id.substr(0, cut);
    constexpr std::string_view online = "online", dotted = ".online";
    return mode == online || (mode.size() > dotted.size() && mode.substr(mode.size() - dotted.size()) == dotted);
}

// A joiner never writes an online career's addon data: the host's copy replaces it at each load. The restore before
// career.loaded writes it on either role.
inline bool may_write(Role role, bool online_id, bool restoring) { return !online_id || role != Role::joiner || restoring; }

// What the gate decided for a career.loaded edge. online: an online career; room: the room's career, keyed by shared
// (empty: a new career the game has not named yet, which runs under a provisional online id until it does); held: the
// edge waits; created: the career is new to this game.
struct Load {
    bool online = false, room = false, held = false, created = false;
    std::string shared, why;
};

enum class Named { accepted, same, refused, invalid, left };

class Gate {
public:
    void boot(const Boot &b)
    {
        boot_ = b;
        room_ = b.room;
        career_ = b.career;
        role_ = b.role;
        code_ = b.code;
        expected_ = b.shared;
        created_ = b.career && b.shared.empty();
    }

    const Boot &booted() const { return boot_; }
    bool room() const { return room_; }
    bool career_room() const { return career_; }
    Role role() const { return role_; }
    const std::string &code() const { return code_; }
    void set_code(std::string code) { code_ = std::move(code); }
    const std::string &room_career() const { return expected_; }
    bool held() const { return held_; }
    bool due() const { return held_ && due_; }
    bool online_now() const { return loaded_online_ && !held_; }

    // A career.loaded edge. label_known: the game mode's label was read; online_label: it is an online career mode.
    Load load(bool online_label, bool label_known)
    {
        Load l;
        l.online = online_label || (!label_known && career_);
        loaded_online_ = l.online;
        keyed_ = false;
        if (!l.online || !career_)
            return l;
        if (named_.empty()) {
            held_ = true;
            due_ = false;
            l.online = l.room = l.held = true;
            l.why = expected_.empty() ? "a new career: it loads at Team HQ, or once the game names it"
                                      : "the game has not confirmed it loaded the room's career " + expected_;
            return l;
        }
        return release();
    }

    // The game or the session plugin names the room's career. A shared id makes this game a career room's; an empty
    // id with a role makes it a career room whose career is not made yet, and with no role leaves the room. Another
    // career is refused while the room's career is loaded or held.
    Named name(const std::string &shared, Role role, std::string &why)
    {
        bool busy = held_ || (loaded_online_ && career_ && keyed_);
        if (shared.empty() && (role != Role::none || room_)) {
            if (busy) {
                why = expected_.empty() ? "the room's career is loaded" : "the room's career " + expected_ + " is loaded";
                return Named::refused;
            }
            if (role == Role::none) {
                room_ = career_ = created_ = false;
                role_ = Role::none;
                code_.clear();
                expected_.clear();
                named_.clear();
                return Named::left;
            }
            bool again = career_ && expected_.empty() && role_ == role;
            room_ = career_ = true;
            role_ = role;
            expected_.clear();
            named_.clear();
            created_ = !loaded_online_;
            return again ? Named::same : Named::accepted;
        }
        if (!shared_id_ok(shared)) {
            why = "'" + shared + "' is not a shared career id";
            return Named::invalid;
        }
        if (!expected_.empty() && shared != expected_) {
            if (busy) {
                why = "this room's career is " + expected_;
                return Named::refused;
            }
            named_.clear();
            created_ = false;
        }
        if (role != Role::none)
            role_ = role;
        room_ = career_ = true;
        if (shared == named_)
            return Named::same;
        expected_ = named_ = shared;
        if (held_)
            due_ = true;
        else if (loaded_online_ && !keyed_)
            rekey_ = keyed_ = true;
        return Named::accepted;
    }

    // Team HQ entered while the load is held: the game is in the room's career once it shows its Team HQ.
    Load hub()
    {
        if (!held_)
            return {};
        named_ = expected_;
        return release();
    }

    Load take()
    {
        if (!due()) {
            Load l;
            l.online = l.room = l.held = held_;
            return l;
        }
        return release();
    }

    // The shared id a career loaded under a provisional or save slot id was named since (a re-key to do), else empty.
    std::string take_rekey()
    {
        std::string to = rekey_ ? named_ : std::string();
        rekey_ = false;
        return to;
    }

    // A career.unloaded edge: true when its load was held, so nothing announced it.
    bool unloaded()
    {
        bool was = held_;
        held_ = due_ = loaded_online_ = keyed_ = rekey_ = false;
        named_.clear();
        return was;
    }

private:
    Load release()
    {
        Load l;
        l.online = l.room = true;
        l.shared = named_;
        l.created = created_;
        created_ = held_ = due_ = false;
        loaded_online_ = true;
        keyed_ = !named_.empty();
        return l;
    }

    Boot boot_;
    Role role_ = Role::none;
    std::string code_, expected_, named_;
    bool room_ = false, career_ = false;
    bool held_ = false, due_ = false, created_ = false, loaded_online_ = false, keyed_ = false, rekey_ = false;
};

// What the session plugin says about the room (session host room_terms): its code and the room career's addon set,
// the addons both games run (S_API addons.set: [{"id", ...}], or {"set": [...]}; null: none known). A key the call
// leaves out keeps its value.
struct Terms {
    bool has_code = false, has_set = false, set_known = false;
    std::string code;
    std::set<std::string> set;
};

inline bool terms_of(std::string_view text, Terms &t, std::string &why)
{
    swofty::json::Error e;
    swofty::json::Value v = swofty::json::parse(text, &e);
    if (!e.ok() || !v.is_object()) {
        why = "the room terms are not a JSON object";
        return false;
    }
    t = Terms{};
    if (v.contains("code")) {
        std::string_view code = v["code"].as_string();
        if (code.size() > 32) {
            why = "the room code is over 32 characters";
            return false;
        }
        t.has_code = true;
        t.code = std::string(code);
    }
    if (!v.contains("addons"))
        return true;
    const swofty::json::Value &a = v["addons"];
    t.has_set = true;
    if (a.is_null())
        return true;
    const swofty::json::Array *list = a.is_object() ? a["set"].if_array() : a.if_array();
    if (!list) {
        why = "addons is not a list of addons";
        return false;
    }
    for (const swofty::json::Value &entry : *list) {
        std::string_view id = entry.is_string() ? entry.as_string() : entry["id"].as_string();
        if (id.empty() || id.size() > 96) {
            why = "an addon of the set has no id";
            return false;
        }
        t.set.emplace(id);
    }
    t.set_known = true;
    return true;
}

// What a career.loaded runs, in order: an online career's shared data is restored before the appliers activate and
// before any handler hears career.loaded, and the career saves name the career (saves::current) before the first
// handler, a legacy subscriber or a hook handler, hears it.
struct LoadSteps {
    std::function<void()> restore, activate, name, announce;
};

inline void run_load(const Load &l, const LoadSteps &s)
{
    if (!l.shared.empty() && s.restore)
        s.restore();
    if (s.activate)
        s.activate();
    if (s.name)
        s.name();
    if (s.announce)
        s.announce();
}

}
