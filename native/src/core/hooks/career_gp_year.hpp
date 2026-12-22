#pragma once
#include <string>
#include <string_view>

#include "core/hooks/dispatch.hpp"
#include <swofty/systems/ui.hpp>

namespace swofty_core::hooks::gp_year {

inline constexpr char OPTION[] = "career_gp_year";

// Only the two F1 title keys for the career's starting season. In particular, the 2026 data also
// points at the 2025 keys for last season's titles. Imola inherits its current title from 2025.
inline std::string_view source_year(std::string_view key, int base)
{
    constexpr std::string_view prefix = "lng_track_";
    if (!key.starts_with(prefix))
        return {};
    key.remove_prefix(prefix.size());
    if (key.size() < 3 || key.substr(0, 3).find_first_not_of("abcdefghijklmnopqrstuvwxyz") != std::string_view::npos)
        return {};
    auto code = key.substr(0, 3);
    key.remove_prefix(3);
    if (base == 2026 && (key == "_gp_title_26" || key == "_gp_title_multiline_26"))
        return "2026";
    if ((base == 2025 || code == "imo") && (key == "_gp_title" || key == "_gp_title_multiline"))
        return "2025";
    return {};
}

inline int display_year(const Facts &facts, int base)
{
    const auto &career = *facts.career;
    int index = facts.session->season_index;
    // A stock career can keep its opening year when it runs out of career.season records.
    // A package year or a report for this season is already the display year.
    if (career.year && (career.year_index < 0 || career.year_index == index))
        return career.year;
    if (career.data_group == "f1_career_progressive" || index < 0)
        return 0;
    return base + index;
}

inline int title(void *, SwoftyHookCall *call)
{
    auto &e = *static_cast<swofty::ui::events::LangLookup *>(call->payload);
    const auto &facts = static_cast<const Context *>(call->context)->facts();
    if (!facts.session || !facts.career || setup_mode_of(facts).starts_with("f2"))
        return 0;
    int base = uses_2026_titles(facts) ? 2026 : 2025;
    int current = display_year(facts, base);
    if (!current)
        return 0;
    // Only keys bound to the active addon's GP fields qualify for an added year.
    bool custom = !e.key().empty() && (e.key() == facts.session->gp_grid_key || e.key() == facts.session->gp_card_key);
    auto source = source_year(e.key(), base);
    if (!custom && (source.empty() || (facts.session->season_index == 0 && current == base)))
        return 0;

    // The year can precede the name. Overlapping matches also rule out longer numbers.
    auto text = e.text();
    if (text.empty() || text == e.key())
        return 0;
    auto at = text.npos;
    for (size_t i = 0; i + 4 <= text.size(); ++i) {
        if (text.substr(i, 4).find_first_not_of("0123456789") != text.npos)
            continue;
        if (at != text.npos)
            return 0;
        at = i;
    }
    auto year = std::to_string(current);
    std::string result(text);
    if (at == text.npos) {
        auto last = text.find_last_not_of(" \t\r\n");
        if (!custom || last == text.npos)
            return 0;
        result.insert(last + 1, " " + year);
    } else {
        // A custom track can supply one title for both F1 seasons. Preserve historical titles.
        auto date = text.substr(at, 4);
        if (date == year || (custom ? date != "2025" && date != "2026" : date != source))
            return 0;
        result.replace(at, 4, year);
    }
    e.set_text(result);
    return 0;
}

inline void attach(Table &t)
{
    // Run before normal addon handlers so they can still supply their own title.
    constexpr auto scope = R"([{"mode":["driver_career","my_team"],"session_type":"race",)"
                           R"("data_group":["f1_career_2025","f1_career_2026","f1_career_progressive"]}])";
    t.attach("swofty.core", swofty::ui::events::LangLookup::point, SWOFTY_PHASE_BEFORE, 1000000, scope, title, nullptr, nullptr);
}

}
