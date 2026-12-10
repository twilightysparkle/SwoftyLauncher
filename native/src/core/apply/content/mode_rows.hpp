#pragma once

#include "core/apply/content/career_rows.hpp"
#include "core/apply/content/rows.hpp"

#include <map>
#include <set>
#include <string>
#include <vector>

// Lowers an online_career career.mode record to its game mode row: game_modes.ModeChampionship <row>, a copy of the
// online row `from` (career_25_online) under the record's stat_id, saved in its save_container (absent: the row's
// name), and its championship F1_<row>, a copy of the online row's championship that takes every field it shares with
// the championship of the offline row `like` (its season, entrant list, setup data and data groups) and like's shared
// components with the online group in place of the offline one. The row runs like's event list and setup modes and is
// offered in every content set that offers like. A stat_id or row another record took first is refused, and so is a
// record whose `needs` content this game has not shown it owns (owned: swofty\entitlements.json from an earlier
// start). Another kind of mode record lowers to nothing.

namespace swofty_core::apply::content {

inline constexpr const char *MODES = "game_modes";
inline constexpr const char *MODE_ROW = "ModeChampionship";
inline constexpr const char *CHAMPIONSHIPS = "championships";
inline constexpr const char *CONTENT_SETS = "content_sets";
inline constexpr const char *ONLINE_FROM = "career_25_online";

inline bool online_row_name(std::string_view row)
{
    constexpr std::string_view head = "career_", tail = "_online";
    if (row.size() <= head.size() + tail.size() || row.substr(0, head.size()) != head ||
        row.substr(row.size() - tail.size()) != tail)
        return false;
    for (char c : row.substr(head.size(), row.size() - head.size() - tail.size()))
        if (c < '0' || c > '9')
            return false;
    return true;
}

inline bool online_mode_record(const Value &rec) { return rec["kind"].as_string() == "online_career"; }

// A row's fields and the fields of the rows nested in it, relative to the row, with their values (the row key
// catalogue's shapes).
inline void row_fields(const Read &read, const std::string &path, const std::string &rel, std::map<std::string, std::string> &out,
                       int depth = 0)
{
    const std::vector<std::string> *entries = rows::Keys::builtin().get(rows::shape_of(path));
    if (!entries || depth > 8)
        return;
    for (const std::string &e : *entries) {
        if (e.empty() || e[0] != '+') {
            if (auto v = read(path + "." + e))
                out[rel + e] = *v;
            continue;
        }
        std::string sub = e.substr(1), head, word = sub;
        if (auto dot = sub.rfind('.'); dot != std::string::npos) {
            head = sub.substr(0, dot + 1);
            word = sub.substr(dot + 1);
        }
        std::string container = head.empty() ? path : path + "." + head.substr(0, head.size() - 1);
        auto n = count_of(read, container, word);
        for (int64_t i = 0; n && i < *n && i < 256; i++)
            row_fields(read, container + "." + word + "_" + std::to_string(i), rel + head + word + "_" + std::to_string(i) + ".",
                       out, depth + 1);
    }
}

inline std::string online_components(const std::string &like, const std::string &online)
{
    auto ends = [](const std::string &s, std::string_view tail) {
        return s.size() > tail.size() && s.compare(s.size() - tail.size(), tail.size(), tail) == 0;
    };
    std::vector<std::string> from;
    for (auto &c : comma_items(online))
        if (ends(c, "_online_components"))
            from.push_back(c);
    std::vector<std::string> out;
    bool placed = false;
    for (auto &c : comma_items(like)) {
        if (!ends(c, "_offline_components")) {
            out.push_back(c);
            continue;
        }
        if (!placed)
            out.insert(out.end(), from.begin(), from.end());
        placed = true;
    }
    for (auto &c : from)
        if (std::find(out.begin(), out.end(), c) == out.end())
            out.push_back(c);
    std::string text;
    for (auto &c : out)
        text += (text.empty() ? "" : ",") + c;
    return text;
}

// The rows and stat ids the online mode records claimed at this boot, in load order, owned or not.
using ModeClaims = std::map<std::string, std::string>;

inline void lower_online_mode(const std::string &id, const Value &rec, const Read &read, const std::set<std::string> &owned,
                              ModeClaims &claims, Plan &plan)
{
    plan.owner = addon_of(id);
    std::string head = "career.mode " + id + ": ";
    auto refuse = [&](const std::string &why) {
        plan.refused++;
        plan.lines.push_back(why);
    };
    std::string row(rec["row"].as_string()), like(rec["like"].as_string()),
        from = rec["from"].as_string().empty() ? std::string(ONLINE_FROM) : std::string(rec["from"].as_string());
    if (!online_row_name(row))
        return refuse("row '" + row + "' is not career_<n>_online, the name the game's online career modes have");
    if (!rec["stat_id"].is_int() || rec["stat_id"].as_int() < 0)
        return refuse("an online career mode needs an explicit stat_id, the same on every game that runs it");
    std::string stat = std::to_string(rec["stat_id"].as_int());
    for (const std::string &claim : {"stat_id " + stat, "row " + row})
        if (auto [it, fresh] = claims.emplace(claim, id); !fresh && it->second != id)
            return refuse(claim + " is " + it->second + "'s");
    if (std::string needs(rec["needs"].as_string()); !needs.empty() && !owned.count(needs))
        return refuse("needs " + needs + ", which this game has not shown it owns (swofty\\entitlements.json)");
    if (like.empty())
        return refuse("like names no offline career mode row");
    std::string from_at = row_where(read, MODES, MODE_ROW, "_metadata_", from),
                like_at = row_where(read, MODES, MODE_ROW, "_metadata_", like);
    if (from_at.empty() || like_at.empty())
        return refuse("the game has no mode row " + (from_at.empty() ? from : like));
    if (!row_where(read, MODES, MODE_ROW, "_metadata_", row).empty())
        return refuse("the game already has a mode row " + row);
    for (const char *table : {MODE_ROW, "GameMode"}) {
        auto n = count_of(read, MODES, table);
        for (int64_t i = 0; n && i < *n; i++) {
            std::string at = std::string(MODES) + "." + table + "_" + std::to_string(i);
            if (read(at + ".statId") == stat)
                return refuse("stat_id " + stat + " is mode row " + read(at + "._metadata_").value_or(at) + "'s");
        }
    }
    const std::string ref = ".championships.ChampionshipReference_0.Championship";
    std::string from_champ = read(from_at + ref).value_or(""), like_champ = read(like_at + ref).value_or("");
    std::string from_champ_at = row_where(read, CHAMPIONSHIPS, "Championship", "_metadata_", from_champ),
                like_champ_at = row_where(read, CHAMPIONSHIPS, "Championship", "_metadata_", like_champ);
    if (from_champ.empty() || like_champ.empty() || from_champ_at.empty() || like_champ_at.empty())
        return refuse("no championship row for " + (from_champ_at.empty() ? from : like));
    std::string champ = "F1_" + row;
    if (!row_where(read, CHAMPIONSHIPS, "Championship", "_metadata_", champ).empty())
        return refuse("the game already has a championship " + champ);
    std::vector<std::string> sets;
    auto n = count_of(read, CONTENT_SETS, "content_set");
    for (int64_t i = 0; n && i < *n; i++) {
        std::string at = std::string(CONTENT_SETS) + ".content_set_" + std::to_string(i);
        auto modes = comma_items(read(at + ".available_game_modes_0.game_mode_championships").value_or(""));
        if (std::find(modes.begin(), modes.end(), like) != modes.end())
            if (auto name = read(at + "._metadata_"))
                sets.push_back(*name);
    }
    if (sets.empty())
        return refuse("no content set offers " + like + ", so the row would be offered nowhere");

    std::map<std::string, std::string> online, offline;
    row_fields(read, from_champ_at, "", online);
    row_fields(read, like_champ_at, "", offline);
    Value cset = Value::object();
    for (auto &[field, value] : offline) {
        auto it = online.find(field);
        if (it == online.end() || it->second == value || field == "_metadata_" || field == "statId" ||
            field == "shared_components" || field.find("_instancecount_") != std::string::npos)
            continue;
        cset[field] = Value(value);
    }
    cset["_metadata_"] = Value(champ);
    cset["shared_components"] = Value(online_components(offline["shared_components"], online["shared_components"]));
    push_row(plan, CHAMPIONSHIPS, std::string(CHAMPIONSHIPS) + ".Championship[_metadata_=" + from_champ + "]", std::move(cset));

    const std::string setup = "championship_setups.ChampionshipSetupList_0.ChampionshipSetup_0.";
    Value mset =
        Value::object({{"_metadata_", Value(row)},
                       {"statId", Value(stat)},
                       {"save_data.name",
                        Value(rec["save_container"].as_string().empty() ? row : std::string(rec["save_container"].as_string()))},
                       {"championships.ChampionshipReference_0.Championship", Value(champ)}});
    if (read(from_at + "." + setup + "championship")) {
        mset[setup + "championship"] = Value(champ);
        mset[setup + "event_list"] = Value(read(like_at + "." + setup + "event_list").value_or(offline["event_list"]));
    }
    if (auto modes = read(like_at + ".game_setup_modes"))
        mset["game_setup_modes"] = Value(*modes);
    push_row(plan, MODES, std::string(MODES) + "." + MODE_ROW + "[_metadata_=" + from + "]", std::move(mset));
    std::string offered;
    for (auto &set : sets) {
        push_op(plan, append_op(std::string(CONTENT_SETS) + ".content_set[_metadata_=" + set + "]",
                                "available_game_modes_0.game_mode_championships", row));
        offered += (offered.empty() ? "" : ", ") + set;
    }
    plan.lines.push_back(head + "mode row " + row + " (stat_id " + stat + ", from " + from + ") runs " + like +
                         "'s season as championship " + champ + ", offered in content set" + (sets.size() == 1 ? " " : "s ") +
                         offered);
}

}
