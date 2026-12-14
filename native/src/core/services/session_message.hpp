#pragma once

#include <string_view>

namespace session_message {

// A service error can arrive during startup or after the room has opened. The game owns its
// response context. A plugin that saves it to answer on a later tick can outlive the dialog.
template <class Listener, class Reveal> bool offer(const char *id, Listener listener, Reveal reveal)
{
    if (!id)
        return false;
    if (std::string_view(id).starts_with("online_services_generic_exception_")) {
        reveal();
        return false;
    }
    return listener();
}

}
