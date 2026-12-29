#pragma once

struct IDXGISwapChain3;

namespace hud::render_jobs {

// The overlay's present hook, on the game's render thread. Does nothing unless the gate asked for the game's GPU; then
// it takes the adapter from the factory of the game's own swap chain, so the core never makes a DXGI factory of its
// own (perf/sysmem.cpp does not under Wine).
void present(IDXGISwapChain3 *sc);

}
