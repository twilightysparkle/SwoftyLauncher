#pragma once

#include "core/apply/content/career_rules.hpp"
#include "core/boxes/picker/career_rebuild_logic.hpp"

namespace era_picker {

// What a standings rebuild compares to know the season it looked up still stands.
inline career_rebuild::Season career_season_of(swofty_core::registry::Store &st, const swofty_core::registry::Context &ctx,
                                               uintptr_t mode, bool safety_car)
{
    return {ctx.career, ctx.data_group, ctx.has_year ? ctx.year : 0,
            mode,       safety_car,     swofty_core::apply::content::career_records(st)};
}

}
