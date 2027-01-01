#include "core/boxes/picker/season_points_logic.hpp"

namespace era_picker::season_points {

// __finally, not a destructor: the game's exceptions are not the core's, and only SEH runs for both.
void restoring(Call call, void *arg, Call restore, void *held)
{
    __try {
        call(arg);
    } __finally {
        restore(held);
    }
}

}
