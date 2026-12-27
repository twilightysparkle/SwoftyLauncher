#pragma once
#include <cstdint>
#include <optional>
#include <string>
#include <vector>

#include "platform.hpp"

// The starting grid of a race, looked at just before the game puts its first car on it. The game keeps the grid as a
// place for each car and fills a list of cars by place from it, so two cars on one place leave a null in the list, which
// it reads later. It has the places from the career's qualifying results; a car without one there keeps the place of its
// number, whoever else has it (rva 0x22d5c60, Steam 1.11.0).
namespace f1m::grid {

// The sim's start entries, one a car in the order of the cars: the car's place (int32, from 0) and its number (int32).
inline constexpr uintptr_t ENTRIES = 0x972f70, ENTRY_STRIDE = 0x1320, ENTRY_PLACE = 0x7b0, ENTRY_CAR = 0x7b4;
// Where an entry keeps the set-up its car starts with, the fuel in kg first: the game's session start copies the stored
// set-up there (rva 0x22891ae) and then puts it on the car (rva 0x2294cc3). A car starts with 110 kg at most.
inline constexpr uintptr_t ENTRY_FUEL = 0x7c0;
inline constexpr float MAX_START_FUEL_KG = 110;
// The same places by car, a byte each with the car's turn in the pit lane (0xff: none) behind it.
inline constexpr uintptr_t PLACES = 0xe58, PLACES_STRIDE = 2;

// Each car's place, from 0; nothing when a value does not read, or is not what the game's own set-up leaves there.
std::optional<std::vector<int32_t>> read(Platform &p, uintptr_t sim, uintptr_t entries);

// Whether every place has one car.
bool whole(const std::vector<int32_t> &places);

// The places with every car on one of its own: a car alone on its place keeps it, of several on one the car `order` has
// there does, else the first. The others get the free places in the order of `order` (the host's result, the first car
// first; those it does not have come last).
std::vector<int32_t> mended(const std::vector<int32_t> &places, const std::vector<uint8_t> &order);

// Writes the places that are not `before`'s; false, with those put back, when one could not be written.
bool write(Platform &p, uintptr_t sim, uintptr_t entries, const std::vector<int32_t> &before, const std::vector<int32_t> &after);

// "5 1 2": the places from 1, by car.
std::string text(const std::vector<int32_t> &places);

} // namespace f1m::grid
