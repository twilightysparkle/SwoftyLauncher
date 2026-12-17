#pragma once

#include <string_view>

namespace session_message {

// An online services error belongs to a game task that can end before the next tick: the online log-in task
// finishes by itself, with its error, when its dialog does not open, and the task system then frees it. A
// reply saved for a later tick can reach freed memory, so such an error reaches the plugin with no reply and
// no context. A plugin that takes it drops it unanswered: no dialog opens and the task's own no-dialog path
// runs, as when the message system cannot show one. An error the plugin leaves stays with the game, shown
// over the room cover. Every other message reaches the plugin with its reply and context.
inline bool service_error(std::string_view id) { return id.starts_with("online_services_generic_exception_"); }

template <class Listener, class Reveal> bool offer(const char *id, void *reply, void *ctx, Listener listener, Reveal reveal)
{
    if (!id)
        return false;
    if (service_error(id)) {
        if (listener(nullptr, nullptr))
            return true;
        reveal();
        return false;
    }
    return listener(reply, ctx);
}

}
