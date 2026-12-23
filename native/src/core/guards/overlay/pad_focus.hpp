#pragma once

#include <cstdint>
#include <string>

// Keeps controllers from the game while an addon that asked for it holds input focus, and after focus ends until what
// was held then is released, never while the car can be driven (core/hud/focus_hold.hpp).
namespace pad_focus {

// The overlay's focus as it now stands: who holds it (empty when nobody does), when it lapses without a paint, whether
// the holder asked for controllers to be kept, and when that request lapses without the holder reading input.
void focus(const std::string &owner, uint64_t until, bool pads, uint64_t pads_until, uint64_t now);

// One key message or raw key the game window received, and whether it was kept from the game.
void key(uint32_t vk, bool release, bool withheld);

// The game's own DirectInput read; a gamepad's buttons and hats are held, a wheel or joystick is left alone.
void directinput(void *device, uint32_t size, void *state);

// Logs what a focus period kept and let through once its hold is over.
void report(uint64_t now);

}
