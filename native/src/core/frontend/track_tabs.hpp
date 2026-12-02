#pragma once

#include <cstdint>
#include <string>

// The Time Trial and Grand Prix track selects' Base / Addon tabs (track_tabs.cpp), run from the track select guard's
// wraps of the screens' command handlers and of the Grand Prix rounds' refresh.
namespace frontend::track_tabs {

// Resolves the view model calls the tabs make; false with the missing bindings named in `missing`.
bool resolve(std::string &missing);

// Runs a tab command of the Time Trial track select's view model `vm`; true when the command is the tabs' own (or a
// select on an empty tab) and must not reach the game's handler.
bool handled(void *vm, uint32_t hash);

// resolve, plus the calls the Grand Prix tabs add.
bool resolve_grand_prix(std::string &missing);

// Runs a tab command of the Grand Prix track select's view model `vm`; true when the command is the tabs' own.
bool handled_grand_prix(void *vm, uint32_t hash);

// Gives each round of the Grand Prix view model `vm` its tab's list, after the game rebuilt or changed the rounds.
void refreshed_grand_prix(void *vm);

// How many Grand Prix fills ran, so a caller can tell whether a game call already refilled the rounds.
uint64_t grand_prix_fills();

}
