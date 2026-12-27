#pragma once

namespace render::window_wait {

// Runs `done` once `work` is over, also when an exception that a handler further up takes leaves `work`: a graphics
// driver that crashes inside Present can end the call that way, and no line after it runs then.
void run_then(void (*work)(void *), void *at_work, void (*done)(void *), void *at_done);

template <class Work, class Done> void run_then(Work &work, Done &done)
{
    run_then([](void *w) { (*static_cast<Work *>(w))(); }, &work, [](void *d) { (*static_cast<Done *>(d))(); }, &done);
}

}
