#pragma once
#include <algorithm>
#include <cctype>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <set>
#include <string>
#include <string_view>
#include <vector>

#include <swofty/json.hpp>

#include "core/career/online_career_logic.hpp"

namespace career::saves {

using swofty::json::Value;

constexpr int INDEX_VERSION = 1;
constexpr int64_t HEAL_SKEW_S = 2;
constexpr size_t MAX_DATA = size_t(8) << 20;
constexpr size_t MAX_CAREERS = 4096;
constexpr int MAX_SEASONS = 128;

inline const char *const STATUS_PRESENT = "present";
inline const char *const STATUS_MISSING = "missing";
inline const char *const STATUS_DELETED = "deleted";
constexpr uint32_t NO_INDEX = 0xffffffffu;
constexpr uint8_t FLAG_MY_TEAM = 0x20;
constexpr uint8_t FLAG_HIDDEN = 0x41;

struct SlotRead {
    uint64_t id = 0, guid = 0;
    bool details = false;
    std::string name;
    uint8_t setup_mode = 0, flags = 0;
    uint32_t season = NO_INDEX, weekend = NO_INDEX;
    uint16_t team = 0, driver = 0, vehicle = 0;
    uint64_t date = 0;
    uint64_t data = 0, data_size = 0;
    std::string container;
};

inline bool career_slot(const SlotRead &s) { return s.details && !(s.flags & FLAG_HIDDEN) && s.date != 0; }

struct ListContext {
    std::string session, current;
    int64_t now_ms = 0;
    bool complete = true;
    bool at_load = false;
};

struct ListResult {
    std::vector<std::string> added, back, deleted, missing;
    size_t healed = 0;
    bool changed = false;
};

inline std::string slot_key(uint64_t id, uint64_t guid)
{
    char b[24];
    if (guid)
        snprintf(b, sizeof b, "%016llx", (unsigned long long)guid);
    else
        snprintf(b, sizeof b, "%llu", (unsigned long long)id);
    return b;
}

inline std::string slot_key_of(const std::vector<SlotRead> &slots, uint64_t id, bool my_team)
{
    for (const SlotRead &s : slots)
        if (s.id == id && s.details && !!(s.flags & FLAG_MY_TEAM) == my_team)
            return slot_key(s.id, s.guid);
    return {};
}

inline std::string id_tail(std::string_view id)
{
    size_t cut = id.rfind(':');
    return std::string(cut == std::string_view::npos ? id : id.substr(cut + 1));
}

inline std::string_view str(const Value &v, const char *key) { return v[key].as_string(); }

inline bool provisional_tail(std::string_view tail) { return tail.compare(0, 3, "new") == 0; }

inline bool plain_id(std::string_view s, size_t limit = 160)
{
    if (s.empty() || s.size() > limit)
        return false;
    for (unsigned char c : s)
        if (c < 0x20 || c == '"' || c == '\\' || c == '/' || c == 0x7f)
            return false;
    return true;
}

inline bool addon_id(std::string_view s)
{
    if (s.empty() || s.size() > 96)
        return false;
    for (unsigned char c : s)
        if (!(std::isalnum(c) || c == '.' || c == '_' || c == '-'))
            return false;
    return s.front() != '.' && s.find("..") == std::string_view::npos;
}

inline std::string safe_name(std::string_view career)
{
    std::string out;
    for (unsigned char c : career) {
        if (std::isalnum(c) || c == '-' || c == '_' || c == '.')
            out += char(c);
        else {
            static const char hex[] = "0123456789abcdef";
            out += '%';
            out += hex[c >> 4];
            out += hex[c & 15];
        }
    }
    return out;
}

inline std::string data_dir(std::string_view career) { return "careers/data/" + safe_name(career); }

inline std::string data_file(std::string_view career, std::string_view addon)
{
    return data_dir(career) + "/" + std::string(addon) + ".json";
}

inline std::string wrap_data(uint32_t version, const Value &value)
{
    return swofty::json::dump(Value::object({{"version", Value(int64_t(version))}, {"data", value}}));
}

inline bool unwrap_data(const std::string &text, uint32_t &version, std::string &value)
{
    swofty::json::Error e;
    Value v = swofty::json::parse(text, &e);
    if (!e.ok() || !v.is_object() || !v.contains("version") || !v.contains("data") || !v["version"].is_int())
        return false;
    version = uint32_t(v["version"].as_int());
    value = swofty::json::dump(v["data"]);
    return true;
}

// A career's data folder entry <addon>.json: the addon id, else empty.
inline std::string addon_of_file(std::string_view name)
{
    constexpr std::string_view ext = ".json";
    if (name.size() <= ext.size() || name.substr(name.size() - ext.size()) != ext)
        return {};
    std::string_view addon = name.substr(0, name.size() - ext.size());
    return addon_id(addon) ? std::string(addon) : std::string();
}

// One addon's data in data_export and data_import's shape {"<addon>": {"version": n, "data": <json>}}.
struct AddonData {
    std::string addon;
    uint32_t version = 0;
    Value data;
};

inline std::string export_json(const std::vector<AddonData> &list)
{
    Value out = Value::object();
    for (const AddonData &a : list)
        out[a.addon] = Value::object({{"version", Value(int64_t(a.version))}, {"data", a.data}});
    return swofty::json::dump(out);
}

inline bool import_entries(std::string_view text, std::vector<AddonData> &out, std::string &why)
{
    out.clear();
    swofty::json::Error e;
    Value v = swofty::json::parse(text, &e);
    const swofty::json::Object *o = e.ok() ? v.if_object() : nullptr;
    if (!o) {
        why = "not a JSON object";
        return false;
    }
    for (const auto &[addon, entry] : *o) {
        if (!addon_id(addon)) {
            why = "'" + std::string(addon) + "' is not an addon id";
            return false;
        }
        const Value &version = entry["version"];
        if (!entry.is_object() || !version.is_int() || version.as_int() < 0 || version.as_int() > 0xffffffffll ||
            !entry.contains("data")) {
            why = std::string(addon) + " is not {\"version\", \"data\"}";
            return false;
        }
        if (swofty::json::dump(entry["data"]).size() > MAX_DATA) {
            why = std::string(addon) + "'s data is over " + std::to_string(MAX_DATA) + " bytes";
            return false;
        }
        out.push_back({std::string(addon), uint32_t(version.as_int()), entry["data"]});
    }
    return true;
}

struct Need {
    std::string id, range, why;
};

inline constexpr std::string_view CALENDAR_WHY = "the career's race calendar";
inline constexpr std::string_view CALENDAR_TRACK_WHY = "a track in the career's calendar";

// The whys a calendar need may take over: an addon listed only because it was on, or only for the driver's look.
inline bool weak_why(std::string_view why)
{
    return why.empty() || why == "database rows in the save" || why == "a track its sessions loaded" ||
           why == "the look of the career's driver";
}

struct NeedChange {
    std::vector<std::string> added, removed;
};

class Index {
public:
    bool load(const std::string &text)
    {
        careers_.clear();
        if (text.empty())
            return true;
        swofty::json::Error e;
        Value v = swofty::json::parse(text, &e);
        if (!e.ok())
            return false;
        const swofty::json::Array *list = v.is_array() ? v.if_array() : v["careers"].if_array();
        if (!list)
            return false;
        for (const Value &c : *list)
            if (c.is_object() && plain_id(c["career"].as_string()) && careers_.size() < MAX_CAREERS)
                careers_.push_back(c);
        return true;
    }

    size_t size() const { return careers_.size(); }

    Value *find(std::string_view id)
    {
        for (Value &c : careers_)
            if (c["career"].as_string() == id)
                return &c;
        return nullptr;
    }

    const Value *find(std::string_view id) const { return const_cast<Index *>(this)->find(id); }

    bool knows(std::string_view id) const { return find(id) != nullptr; }

    std::vector<std::string> ids_of(std::string_view id) const
    {
        const Value *row = find(id);
        for (size_t i = 0; !row && i < careers_.size(); ++i)
            if (const swofty::json::Array *was = careers_[i]["renamed_from"].if_array())
                for (const Value &w : *was)
                    if (w.as_string() == id)
                        row = &careers_[i];
        std::vector<std::string> out;
        if (!row) {
            out.emplace_back(id);
            return out;
        }
        out.emplace_back(str(*row, "career"));
        if (const swofty::json::Array *was = (*row)["renamed_from"].if_array())
            for (const Value &w : *was)
                if (w.as_string() != out[0])
                    out.emplace_back(w.as_string());
        return out;
    }

    Value &touch(std::string_view id)
    {
        if (Value *c = find(id))
            return *c;
        Value rec = Value::object();
        rec["career"] = Value(std::string(id));
        rec["status"] = Value(STATUS_PRESENT);
        careers_.push_back(std::move(rec));
        return careers_.back();
    }

    void set_text(std::string_view id, const char *key, std::string_view value)
    {
        if (!value.empty())
            touch(id)[key] = Value(std::string(value));
    }

    void set_int(std::string_view id, const char *key, int64_t value) { touch(id)[key] = Value(value); }

    // The look the career's own driver wears, from its entrant's handle: the stat id over the kind. A look made in
    // the game (another kind) or none names no database row, so the record keeps none.
    void set_look(std::string_view id, uint32_t handle)
    {
        constexpr uint32_t NO_LOOK = 0x3fff;
        uint32_t stat = handle >> 16;
        Value &c = touch(id);
        if ((handle & 0xff) == 0 && stat < NO_LOOK)
            c["look_raw"] = Value(int64_t(stat));
        else
            c.erase("look_raw");
    }

    // The year an addon's clock reported for a season index. Entries past it are dropped: those seasons have not been
    // reached in the save that is loaded.
    bool season_reported(std::string_view id, int index, int year)
    {
        if (index < 0 || index >= MAX_SEASONS || year <= 0)
            return false;
        Value &c = touch(id);
        Value years = Value::object();
        if (const swofty::json::Object *was = c["season_years"].if_object())
            for (const auto &[k, v] : *was)
                if (std::atoi(std::string(k).c_str()) < index)
                    years[std::string(k)] = v;
        years[std::to_string(index)] = Value(int64_t(year));
        if (swofty::json::dump(c["season_years"]) == swofty::json::dump(years))
            return false;
        c["season_years"] = std::move(years);
        return true;
    }

    int season_year(std::string_view id, int index) const
    {
        const Value *c = find(id);
        if (!c || index < 0)
            return 0;
        const Value &year = (*c)["season_years"][std::to_string(index).c_str()];
        return year.is_int() ? int(year.as_int()) : 0;
    }

    void saved(std::string_view id, int64_t now_ms)
    {
        Value &c = touch(id);
        c["last_saved"] = Value(now_ms);
        c["status"] = Value(STATUS_PRESENT);
    }

    void need(std::string_view id, const Need &n)
    {
        Value &c = touch(id);
        Value &list = c["addons"];
        if (!list.is_array())
            list = Value::array();
        for (Value &a : *list.if_array())
            if (a["id"].as_string() == n.id) {
                if (!n.range.empty())
                    a["need"] = Value(n.range);
                if (!n.why.empty())
                    a["why"] = Value(n.why);
                return;
            }
        Value a = Value::object({{"id", Value(n.id)}});
        if (!n.range.empty())
            a["need"] = Value(n.range);
        if (!n.why.empty())
            a["why"] = Value(n.why);
        list.push_back(std::move(a));
    }

    // The addons of the drivers on the grid as last read, replaced whole, so one whose last driver left goes. Kept apart
    // from the needs: a career loads without them.
    void grid(std::string_view id, const std::set<std::string> &owners)
    {
        Value &c = touch(id);
        if (owners.empty()) {
            c.erase("grid");
            return;
        }
        Value list = Value::array();
        for (const std::string &addon : owners)
            if (addon_id(addon))
                list.push_back(Value(addon));
        c["grid"] = std::move(list);
    }

    // Lists the owners of the calendar's entries. An addon the career already needs for something stronger keeps that
    // `why` and notes this one in `calendar`, so it stays a calendar need when the other ends. With `complete`, a need
    // or note of this `why` goes when its addon is on and owns none any more, and an entry with another calendar reason
    // noted falls back to that one; with the addon off the game has dropped the entries, so it stays.
    NeedChange calendar_needs(std::string_view id, std::string_view why, bool complete, const std::set<std::string> &owners,
                              const std::set<std::string> &active)
    {
        NeedChange out;
        if (!complete && owners.empty())
            return out;
        Value &c = touch(id);
        const Value &record = c;
        if (const swofty::json::Array *list = record["addons"].if_array(); list && complete) {
            Value kept = Value::array();
            bool changed = false;
            for (const Value &a : *list) {
                std::string addon(a["id"].as_string());
                bool gone = active.count(addon) && !owners.count(addon);
                if (gone && a["why"].as_string() == why && (!a.contains("calendar") || a["calendar"].as_string() == why)) {
                    out.removed.push_back(addon);
                    changed = true;
                    continue;
                }
                Value entry = a;
                if (gone && a["why"].as_string() == why) {
                    entry["why"] = Value(std::string(a["calendar"].as_string()));
                    entry.erase("calendar");
                    changed = true;
                } else if (gone && a["calendar"].as_string() == why) {
                    entry.erase("calendar");
                    changed = true;
                }
                kept.push_back(std::move(entry));
            }
            if (changed)
                c["addons"] = std::move(kept);
        }
        for (const std::string &addon : owners) {
            std::string had;
            bool listed = false;
            if (const swofty::json::Array *list = record["addons"].if_array())
                for (const Value &a : *list)
                    if (a["id"].as_string() == addon)
                        listed = true, had = std::string(a["why"].as_string());
            if (listed && !weak_why(had)) {
                if (had != why)
                    note_calendar(c, addon, why);
                continue;
            }
            need(id, {addon, "", std::string(why)});
            out.added.push_back(addon);
        }
        return out;
    }

    // The game drops a date whose row is gone as it loads a career, so once the career's save slot is written again
    // (its date is past `played_at_load`) it holds no date of an addon that was off. Those stop being calendar needs.
    std::vector<std::string> calendar_saved_without(std::string_view id, int64_t played_at_load, const std::set<std::string> &on)
    {
        if (!played_at_load || last_played(id) <= played_at_load)
            return {};
        std::set<std::string> off;
        const Value &record = *find(id);
        if (const swofty::json::Array *list = record["addons"].if_array())
            for (const Value &a : *list)
                if (std::string addon(a["id"].as_string()); !on.count(addon))
                    off.insert(std::move(addon));
        return calendar_needs(id, CALENDAR_WHY, true, {}, off).removed;
    }

    // When the career's save slot was last written, as the game's slot list has it; 0 with no slot listed for it.
    int64_t last_played(std::string_view id)
    {
        const Value *c = find(id);
        return c && (*c)["last_played"].is_int() ? (*c)["last_played"].as_int() : 0;
    }

    // The codes of the sponsors the player's team holds. The game drops the record of a sponsor it has no definition for
    // while it loads, so a remembered code it does not define now stays.
    void sponsors(std::string_view id, const std::vector<std::string> &recorded, const std::vector<std::string> &defined)
    {
        Value &c = touch(id);
        const std::set<std::string> known(defined.begin(), defined.end());
        std::set<std::string> now(recorded.begin(), recorded.end());
        if (const swofty::json::Array *was = c["sponsors"].if_array())
            for (const Value &code : *was)
                if (std::string s(code.as_string()); !s.empty() && !known.count(s))
                    now.insert(std::move(s));
        if (now.empty()) {
            c.erase("sponsors");
            return;
        }
        Value list = Value::array();
        for (const std::string &code : now)
            list.push_back(Value(code));
        c["sponsors"] = std::move(list);
    }

    std::set<std::string> found_in(const std::set<std::string> &keys) const
    {
        std::set<std::string> out;
        for (const Value &c : careers_) {
            std::string id(c["career"].as_string());
            size_t cut = id.rfind(':');
            std::string tail = cut == std::string::npos ? id : id.substr(cut + 1);
            if (tail.compare(0, 3, "new") == 0 || keys.count(tail))
                out.insert(id);
        }
        return out;
    }

    std::vector<std::string> reconcile(const std::set<std::string> &present)
    {
        std::vector<std::string> gone;
        for (Value &c : careers_) {
            std::string id(c["career"].as_string());
            bool here = present.count(id) != 0;
            bool was_missing = c["status"].as_string() == STATUS_MISSING;
            if (here) {
                c["status"] = Value(STATUS_PRESENT);
            } else if (!was_missing) {
                c["status"] = Value(STATUS_MISSING);
                gone.push_back(id);
            }
        }
        return gone;
    }

    std::string career_for_slot(std::string_view key)
    {
        Value *c = find_by_tail(key);
        return c ? std::string(c->operator[]("career").as_string()) : std::string();
    }

    std::string content_for_slot(std::string_view key)
    {
        Value *c = find_by_tail(key);
        return c ? std::string(c->operator[]("content").as_string()) : std::string();
    }

    Value *find_by_tail(std::string_view key)
    {
        for (Value &c : careers_)
            if (id_tail(c["career"].as_string()) == key && !career::online::is_online_id(c["career"].as_string()))
                return &c;
        return nullptr;
    }

    bool adopt(std::string_view id)
    {
        if (find(id))
            return false;
        std::string tail = id_tail(id);
        if (provisional_tail(tail) || career::online::is_online_id(id))
            return false;
        Value *c = find_by_tail(tail);
        if (!c || str(*c, "source") != "slots")
            return false;
        std::string was(str(*c, "career"));
        Value &from = (*c)["renamed_from"];
        if (!from.is_array())
            from = Value::array();
        bool known = false;
        for (const Value &w : *from.if_array())
            known = known || w.as_string() == was;
        if (!known)
            from.push_back(Value(was));
        (*c)["career"] = Value(std::string(id));
        c->erase("source");
        return true;
    }

    bool promote(std::string_view from, std::string_view to)
    {
        if (from == to || !find(from))
            return false;
        Value *slot_row = find(to);
        if (!slot_row && !career::online::is_online_id(to)) {
            Value *s = find_by_tail(id_tail(to));
            slot_row = s && str(*s, "source") == "slots" ? s : nullptr;
        }
        if (!slot_row) {
            Value *c = find(from);
            std::string was(str(*c, "career"));
            note_was(*c, was);
            (*c)["career"] = Value(std::string(to));
            return true;
        }
        std::string from_id(from);
        Value prov = *find(from);
        std::string slot_id(str(*slot_row, "career"));
        merge(*slot_row, prov);
        note_was(*slot_row, slot_id);
        note_was(*slot_row, from_id);
        (*slot_row)["career"] = Value(std::string(to));
        slot_row->erase("source");
        std::erase_if(careers_, [&](const Value &c) { return str(c, "career") == from_id; });
        return true;
    }

    size_t heal(std::string_view current = {})
    {
        size_t healed = 0;
        for (;;) {
            std::string prov_id, slot_id;
            for (const Value &p : careers_) {
                std::string pid(str(p, "career"));
                if (pid == current || !provisional_tail(id_tail(pid)) || career::online::is_online_id(pid) ||
                    str(p, "content").empty() || !p["last_saved"].is_int())
                    continue;
                std::string match = unique_slot_for(p);
                if (match.empty())
                    continue;
                prov_id = pid;
                slot_id = match;
                break;
            }
            if (prov_id.empty())
                return healed;
            Value prov = *find(prov_id);
            Value *slot_row = find(slot_id);
            merge(*slot_row, prov);
            note_was(*slot_row, prov_id);
            std::erase_if(careers_, [&](const Value &c) { return str(c, "career") == prov_id; });
            healed++;
        }
    }

    ListResult apply_list(const std::vector<SlotRead> &now, const ListContext &ctx)
    {
        ListResult out;
        std::set<std::string> seen;
        std::set<std::string> kept_this_session;
        std::set<std::string> slot_modes;
        for (const Value &c : careers_)
            if (c["listed_session"].as_string() == ctx.session)
                kept_this_session.insert(std::string(c["career"].as_string()));
        bool any_known = false;
        for (const SlotRead &s : now) {
            std::string key = slot_key(s.id, s.guid);
            Value *rec = find_by_tail(key);
            if (!career_slot(s)) {
                if (!rec)
                    continue;
                if (str(*rec, "source") == "slots") {
                    careers_.erase(careers_.begin() + (rec - careers_.data()));
                    out.changed = true;
                } else
                    seen.insert(std::string(str(*rec, "career")));
                continue;
            }
            if (!rec) {
                if (careers_.size() >= MAX_CAREERS)
                    continue;
                std::string kind = s.flags & FLAG_MY_TEAM ? "my_team" : "driver_career";
                rec = &touch(kind + ":" + key);
                (*rec)["source"] = Value("slots");
                out.added.push_back(std::string(str(*rec, "career")));
                out.changed = true;
            } else {
                any_known = any_known || kept_this_session.count(std::string(str(*rec, "career"))) != 0;
                std::string st(str(*rec, "status"));
                if (st == STATUS_MISSING || st == STATUS_DELETED) {
                    out.back.push_back(std::string(str(*rec, "career")));
                    out.changed = true;
                }
            }
            std::string id(str(*rec, "career"));
            seen.insert(id);
            slot_modes.insert(s.flags & FLAG_MY_TEAM ? "my_team" : "driver_career");
            (*rec)["status"] = Value(STATUS_PRESENT);
            (*rec)["listed_session"] = Value(ctx.session);
            (*rec)["listed_at"] = Value(ctx.now_ms);
            (*rec)["slot"] = Value(key);
            if (str(*rec, "mode").empty())
                (*rec)["mode"] = Value(std::string(s.flags & FLAG_MY_TEAM ? "my_team" : "driver_career"));
            bool same = id == ctx.current;
            if (!same && rec->contains("driver_raw") && (*rec)["driver_raw"].as_int() != s.driver)
                rec->erase("driver");
            if (!same && rec->contains("team_raw") && (*rec)["team_raw"].as_int() != s.team)
                rec->erase("team");
            (*rec)["driver_raw"] = Value(int64_t(s.driver));
            (*rec)["team_raw"] = Value(int64_t(s.team));
            (*rec)["vehicle_raw"] = Value(int64_t(s.vehicle));
            if (!s.name.empty())
                (*rec)["slot_name"] = Value(s.name);
            if (s.season != NO_INDEX)
                (*rec)["slot_season"] = Value(int64_t(s.season) + 1);
            if (s.weekend != NO_INDEX)
                (*rec)["slot_weekend"] = Value(int64_t(s.weekend));
            if (s.date)
                (*rec)["last_played"] = Value(int64_t(s.date));
            if (s.flags & FLAG_HIDDEN)
                (*rec)["hidden"] = Value(true);
            else
                rec->erase("hidden");
        }
        out.healed = heal(ctx.current);
        if (out.healed)
            out.changed = true;
        if (!ctx.complete)
            return out;
        bool switched = ctx.at_load && !seen.empty() && !kept_this_session.empty() && !any_known;
        for (Value &c : careers_) {
            std::string id(str(c, "career"));
            if (seen.count(id) || provisional_tail(id_tail(id)) || career::online::is_online_id(id))
                continue;
            std::string st(str(c, "status"));
            if (st == STATUS_DELETED)
                continue;
            if (id.find(':') == std::string::npos && slot_modes.count(std::string(str(c, "mode")))) {
                if (st == STATUS_MISSING) {
                    c["status"] = Value(STATUS_PRESENT);
                    out.changed = true;
                }
                continue;
            }
            bool here = !switched && str(c, "listed_session") == ctx.session;
            if (here) {
                c["status"] = Value(STATUS_DELETED);
                out.deleted.push_back(id);
                out.changed = true;
            } else if (st != STATUS_MISSING) {
                c["status"] = Value(STATUS_MISSING);
                out.missing.push_back(id);
                out.changed = true;
            }
        }
        return out;
    }

    std::vector<std::string> missing_ids() const
    {
        std::vector<std::string> out;
        for (const Value &c : careers_)
            if (c["status"].as_string() == STATUS_MISSING)
                out.emplace_back(c["career"].as_string());
        return out;
    }

    std::string to_json() const
    {
        Value list = Value::array();
        for (const Value &c : careers_)
            list.push_back(c);
        return swofty::json::dump(Value::object({{"version", Value(int64_t(INDEX_VERSION))}, {"careers", std::move(list)}}));
    }

    std::string only_json(const std::vector<std::string> &ids) const
    {
        Value list = Value::array();
        for (const Value &c : careers_)
            if (std::find(ids.begin(), ids.end(), std::string(c["career"].as_string())) != ids.end())
                list.push_back(c);
        return swofty::json::dump(Value::object({{"version", Value(int64_t(INDEX_VERSION))}, {"careers", std::move(list)}}));
    }

private:
    static bool slot_owned(std::string_view key)
    {
        for (std::string_view k :
             {"career", "source", "slot", "slot_name", "slot_season", "slot_weekend", "driver_raw", "team_raw", "vehicle_raw",
              "listed_at", "listed_session", "last_played", "hidden", "status", "renamed_from"})
            if (k == key)
                return true;
        return false;
    }

    static void note_was(Value &c, std::string_view was)
    {
        Value &from = c["renamed_from"];
        if (!from.is_array())
            from = Value::array();
        for (const Value &w : *from.if_array())
            if (w.as_string() == was)
                return;
        from.push_back(Value(std::string(was)));
    }

    // The race dates reason wins over the track one.
    static void note_calendar(Value &career, const std::string &addon, std::string_view why)
    {
        for (Value &a : *career["addons"].if_array())
            if (a["id"].as_string() == addon && (!a.contains("calendar") || why == CALENDAR_WHY))
                a["calendar"] = Value(std::string(why));
    }

    void merge(Value &into, const Value &prov)
    {
        std::string id(str(into, "career"));
        if (const swofty::json::Object *o = prov.if_object())
            for (const auto &[k, v] : *o)
                if (!slot_owned(k) && k != "addons")
                    into[k] = v;
        if (const swofty::json::Array *list = prov["addons"].if_array())
            for (const Value &a : *list) {
                std::string aid(a["id"].as_string());
                if (aid.empty())
                    continue;
                need(id, {aid, std::string(a["need"].as_string()), std::string(a["why"].as_string())});
                if (a.contains("calendar"))
                    note_calendar(into, aid, a["calendar"].as_string());
                if (!a.contains("version"))
                    continue;
                for (Value &m : *into["addons"].if_array())
                    if (m["id"].as_string() == aid && !m.contains("version"))
                        m["version"] = a["version"];
            }
    }

    std::string unique_slot_for(const Value &p) const
    {
        int64_t at = p["last_saved"].as_int() / 1000;
        std::string found;
        for (const Value &s : careers_) {
            if (str(s, "source") != "slots" || !str(s, "content").empty() || !s["last_played"].is_int())
                continue;
            if (str(s, "mode") != str(p, "mode"))
                continue;
            int64_t d = s["last_played"].as_int() - at;
            if (d < -HEAL_SKEW_S || d > HEAL_SKEW_S)
                continue;
            if (!found.empty())
                return {};
            found = std::string(str(s, "career"));
        }
        if (found.empty())
            return {};
        for (const Value &q : careers_) {
            if (&q == &p || !provisional_tail(id_tail(str(q, "career"))) || str(q, "content").empty() ||
                str(q, "mode") != str(p, "mode") || !q["last_saved"].is_int())
                continue;
            int64_t d = q["last_saved"].as_int() / 1000 - at;
            if (d >= -HEAL_SKEW_S && d <= HEAL_SKEW_S)
                return {};
        }
        return found;
    }

    std::vector<Value> careers_;
};

struct Who {
    std::string driver, team;
};

// A career record's driver and team: what an add-on described, else the player's team. The player's driver is a record
// id and no name, and the launcher titles the career with what is stored, so it is never taken.
template <class Player> Who who_of(const std::string &driver, const std::string &team, const Player *player)
{
    Who who{driver, team};
    if (who.team.empty() && player)
        who.team = player->team;
    return who;
}

inline std::string label_of(std::string_view content, std::string_view driver, std::string_view team, int season)
{
    std::string out = std::string(content);
    auto add = [&](std::string_view part) {
        if (!part.empty())
            out += (out.empty() ? "" : ": ") + std::string(part);
    };
    add(driver);
    if (!team.empty())
        out += (out.empty() ? "" : ", ") + std::string(team);
    if (season > 0)
        out += (out.empty() ? "" : ", ") + std::to_string(season);
    return out;
}

}
