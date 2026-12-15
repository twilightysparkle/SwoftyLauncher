#pragma once
#include <cstdint>
#include <functional>
#include <string>
#include <string_view>

#include "platform.hpp"
#include "status.hpp"

// career.flow.blocker_args, the read half: the career game mode's GUI views (fanfares, inbox), found in the
// UManagementGUIEventsManager's TMap<UClass*, view*> by the classes the game's StaticClass thunks answer. The close
// calls themselves wait for this read to be proven in the game.
namespace f1m::gui {

inline constexpr uintptr_t MODE_EVENTS_MANAGER = 0x388, MANAGER_VIEWS = 0xa0;
inline constexpr uintptr_t MAP_DATA = 0, MAP_NUM = 8, MAP_INLINE_BITS = 0x10, MAP_SECONDARY_BITS = 0x20, MAP_NUM_BITS = 0x28;
inline constexpr size_t ELEMENT = 0x18, INLINE_BITS = 128, MAX_VIEWS = 256;

using IsA = std::function<bool(uintptr_t obj, std::string_view cls)>;

struct Rows {
    uintptr_t fanfares_class = 0, mail_class = 0;
};

// {events_manager, views: [{class, view}], fanfares_class, mail_class, fanfares, mail}; refused when the manager is not
// there or its map does not read.
Status views_json(Platform &p, const Rows &rows, uintptr_t mode, const IsA &is_a, std::string *json);

} // namespace f1m::gui
