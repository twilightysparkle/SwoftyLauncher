#pragma once

#include <cstdint>
#include <string>
#include <string_view>

#include "core/career/resume_list_logic.hpp"

// The state a list row's press checks before it calls PressSlot on the stock continue screen (resume_gate_guard.cpp reads the
// fields from the game, this file decides). The mode PressSlot loads the card's slot under comes from the career wizard
// state's data group (the group the pressed career tile wrote there), so the group has to be the career's own content group
// first. The stock continue screen's cards are Game_CareerContinue_ListSlots' first three saves; a row may name an older one.

namespace career::resume_list {

constexpr size_t CARD_COUNT = 3;
constexpr const char *STOCK_GROUP_25 = "f1_career_2025";
constexpr const char *STOCK_GROUP_26 = "f1_career_2026";

struct Card {
    bool read = false, has_save = false;
    uint64_t id = 0;
};

struct Facts {
    size_t row = 0;
    uint8_t pending = 0, busy = 0;
    Card stock[CARD_COUNT];
    Card card0;
    uint64_t target = 0;
    bool listed = false, mode_found = false;
    int64_t mode_stat = -1, want_stat = -1;
    std::string want_group, wizard_group, game_mode;
};

inline bool stock_group(std::string_view group) { return group == STOCK_GROUP_25 || group == STOCK_GROUP_26; }

inline std::string suffix_for(std::string_view group, std::string_view content_suffix)
{
    if (group == STOCK_GROUP_25)
        return "25";
    if (group == STOCK_GROUP_26)
        return "26";
    return std::string(content_suffix);
}

// The data group a row's press loads under: the row's own (a mode with a year in its name), else the group of the
// registered content whose mode container is the row's, else the careers index's.
inline std::string group_choice(const std::string &row, const std::string &content, const std::string &index)
{
    if (!row.empty())
        return row;
    return content.empty() ? index : content;
}

inline bool group_ok(std::string_view want, std::string_view current) { return !want.empty() && current == want; }

inline bool group_needs_write(std::string_view want, std::string_view current) { return !want.empty() && want != current; }

// The continue screen lists its saves under the wizard data group it holds then, so the group is written just before the
// listing of the screen the pressed row opened.
inline bool write_before_lookup(bool target_live, bool target_my_team, bool screen_my_team)
{
    return target_live && target_my_team == screen_my_team;
}

// The listing reads the game mode matching the group without a null check, so it is only written early where that lookup
// can be asked first.
enum class Early { write, unverified, unbound };

inline Early early_write(bool lookup_verified, bool wizard_bound)
{
    if (!lookup_verified)
        return Early::unverified;
    return wizard_bound ? Early::write : Early::unbound;
}

// What the screen's own mode lookup says about the wizard data group it holds now. The listing and StartNewCareer both read
// the mode it finds without a null check.
enum class Modes { unknown, matched, unmatched };

inline Modes modes_of(bool lookup_verified, bool wizard_bound, bool mode_found)
{
    if (!lookup_verified || !wizard_bound)
        return Modes::unknown;
    return mode_found ? Modes::matched : Modes::unmatched;
}

// What a row press wrote to a wizard state, so a refused row leaves the group it found.
struct GroupWrite {
    const void *wizard = nullptr;
    std::string previous, previous_suffix, wrote;
    bool no_mode = false;
};

inline void note_group_write(GroupWrite &w, const void *wizard, std::string_view previous, std::string_view previous_suffix,
                             std::string_view wrote)
{
    if (w.wizard != wizard) {
        w = {};
        w.wizard = wizard;
        w.previous = previous;
        w.previous_suffix = previous_suffix;
    }
    w.wrote = wrote;
}

inline bool restore_group(const GroupWrite &w, std::string_view current, bool no_cards)
{
    return w.wizard && current == w.wrote && w.previous != w.wrote && (w.no_mode || no_cards);
}

// The index of the first candidate word whose wizard state carries `group`, or -1. `group_at(word)` gives the data group of the
// state a word points at (empty when the word is not a readable state). A tile press finds the wizard its route wrote the
// tile's group to this way, so a list row press has a state to write the row's group to when no wizard screen ran.
template <class Words, class GroupAt>
inline int wizard_word_with_group(const Words &words, std::string_view group, GroupAt &&group_at)
{
    if (group.empty())
        return -1;
    int i = 0;
    for (const auto &w : words) {
        if (group_at(w) == group)
            return i;
        ++i;
    }
    return -1;
}

inline int stock_card_index(const Card (&cards)[CARD_COUNT], uint64_t id)
{
    for (size_t i = 0; i < CARD_COUNT; ++i)
        if (cards[i].read && cards[i].has_save && cards[i].id == id)
            return static_cast<int>(i);
    return -1;
}

inline bool stock_has(const Card (&cards)[CARD_COUNT], uint64_t id) { return stock_card_index(cards, id) >= 0; }

inline bool stock_card_can_load(const Facts &f)
{
    return stock_has(f.stock, f.target) || (f.card0.read && f.card0.has_save && f.card0.id != 0);
}

inline std::string group_text(std::string_view g) { return g.empty() ? "(none)" : std::string(g); }

inline std::string busy_reason(const Facts &f)
{
    if (f.pending != 0)
        return "an action is already pending (vm+0x1368 = " + std::to_string(f.pending) + ")";
    if (f.busy != 0)
        return "the screen is busy (vm+0x1380 = " + std::to_string(f.busy) + ")";
    return {};
}

inline std::string no_mode_reason(const Facts &f)
{
    return "no game mode matches the wizard data group " + group_text(f.wizard_group);
}

inline bool refused_for_no_mode(const Facts &f, std::string_view why) { return !f.mode_found && why == no_mode_reason(f); }

inline std::string wizard_reason(const Facts &f)
{
    if (f.want_group.empty())
        return "the career's data group is unknown (the row and the careers index have none)";
    if (f.game_mode.empty())
        return "the row names no game mode";
    if (!group_ok(f.want_group, f.wizard_group))
        return "the wizard data group is " + group_text(f.wizard_group) + ", the career's is " + group_text(f.want_group);
    if (!f.mode_found)
        return no_mode_reason(f);
    if (f.want_stat < 0)
        return "the row's game mode " + f.game_mode + " is not in the game's data";
    if (f.mode_stat != f.want_stat)
        return "the wizard resolves game mode statId " + std::to_string(f.mode_stat) + " for group " +
               group_text(f.wizard_group) + ", the row's career is " + f.game_mode + " (statId " + std::to_string(f.want_stat) +
               ")";
    return {};
}

// A blank stock screen has no card the player can select after the popup closes.
inline bool leave_empty_screen(const Facts &f)
{
    if (!stock_group(f.want_group) || f.pending || f.busy)
        return false;
    for (const Card &card : f.stock)
        if (!card.read || (card.has_save && card.id != 0))
            return false;
    return true;
}

inline std::string opened_refusal(const Facts &f)
{
    std::string r = busy_reason(f);
    if (!r.empty())
        return r;
    if (stock_group(f.want_group) && !stock_card_can_load(f))
        return "the built-in continue screen has no populated card to load slot id " + std::to_string(f.target);
    if (!f.listed && !stock_has(f.stock, f.target))
        return "slot id " + std::to_string(f.target) + " is neither a saved card on the continue screen nor a listed career";
    return {};
}

inline std::string press_refusal(const Facts &f)
{
    std::string r = opened_refusal(f);
    if (!r.empty())
        return r;
    if (stock_group(f.want_group)) {
        if (!stock_has(f.stock, f.target))
            return "no populated card holds the requested slot id " + std::to_string(f.target);
        return wizard_reason(f);
    }
    if (!f.card0.read || !f.card0.has_save)
        return "card 0 has no save, so PressSlot would start a new career (pending 3)";
    if (f.card0.id != f.target)
        return "card 0 holds slot id " + std::to_string(f.card0.id) + ", not " + std::to_string(f.target);
    return wizard_reason(f);
}

// The continue screens whose saves were not listed, and the one already sent back.
struct Unlisted {
    const void *skipped = nullptr, *left = nullptr;
};

// The flows below run over the continue screen the resume gate gives them.
template <class Screen> void leave_once(Unlisted &u, Screen &s)
{
    u.skipped = nullptr;
    s.drop_row();
    if (u.left == s.vm())
        return;
    u.left = s.vm();
    s.leave_unlisted();
}

template <class Screen> void list_saves(Unlisted &u, Screen &s)
{
    u = {};
    if (s.has_row()) {
        const Early early = early_write(s.lookup_verified(), s.wizard_bound());
        if (early != Early::write) {
            s.not_written(early);
        } else {
            s.write_group();
            if (s.modes() == Modes::unmatched) {
                s.no_mode_before_listing();
                s.written().no_mode = true;
                s.restore(false);
            }
        }
    }
    if (s.modes() == Modes::unmatched) {
        u.skipped = s.vm();
        s.not_listed();
        return;
    }
    s.list();
}

// The screen finished its transition in: true when its saves were not listed, so it is left.
template <class Screen> bool arrive_unlisted(Unlisted &u, Screen &s)
{
    if (u.skipped != s.vm())
        return false;
    leave_once(u, s);
    return true;
}

// A card press: true when the game must not get it.
template <class Screen> bool swallow_press(Unlisted &u, Screen &s)
{
    if (u.left != s.vm() && s.modes() != Modes::unmatched)
        return false;
    leave_once(u, s);
    return true;
}

enum class Refused { quiet, unlisted, empty, stay };

template <class Screen> Refused refuse_row(Unlisted &u, Screen &s, const Facts &f, std::string_view why)
{
    if (!busy_reason(f).empty())
        return Refused::quiet;
    const bool no_mode = refused_for_no_mode(f, why) || s.modes() == Modes::unmatched;
    if (no_mode)
        s.written().no_mode = true;
    s.restore(leave_empty_screen(f));
    if (no_mode) {
        leave_once(u, s);
        return Refused::unlisted;
    }
    return leave_empty_screen(f) ? Refused::empty : Refused::stay;
}

inline bool is_new_career_route(std::string_view route) { return route == NEW_CAREER_ROUTE; }

inline bool new_career_live(uint64_t set_at, uint64_t now) { return set_at != 0 && now - set_at <= NEW_CAREER_LIFE_MS; }

}
