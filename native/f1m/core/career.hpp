#pragma once
#include <cstddef>
#include <cstdint>
#include <string>
#include <string_view>

#include "platform.hpp"
#include "status.hpp"

// career.live through the game's own steps, run on the game thread under the save handler's lock: the export
// (DatabaseManager_ExportImage) and the import's steps as SaveGameHandler_ImportCareer runs them (ReleaseCache,
// LoadImage, OnLoadImageFailed on a refusal, RebuildCache). Layouts from the RE lane's structs/SaveGameHandler.h and
// the import's body.
namespace f1m {

namespace career {
// USaveGameHandler: the career's database manager, the lock the import and saves take, and the byte the import
// writes LoadImage's result to when it refuses an image.
inline constexpr uintptr_t HANDLER_DBM = 0x70, HANDLER_LOCK = 0x80, HANDLER_LOADED = 0x249;
// An image above this is refused before the game sees it.
inline constexpr size_t MAX_IMAGE = size_t(1) << 30;
// career.slots: the handler's save state (0 idle, 1 writing "autosave", 2 writing another slot), the save kind of a
// career, FGameStartParams (its size and the FStrings in it), FString and TOptional<FString>.
inline constexpr uintptr_t HANDLER_SAVE_STATE = 0x230;
inline constexpr uintptr_t SAVE_KIND_CAREER = 0;
inline constexpr size_t START_PARAMS_SIZE = 0x650;
inline constexpr uintptr_t START_PARAMS_STRINGS[] = {0x600, 0x610, 0x630};
inline constexpr size_t FSTRING_SIZE = 0x10, OPTIONAL_STRING_SIZE = 0x18, OPTIONAL_SET = 0x10, DELEGATE_SIZE = 0x20;
// std-owned slots are the std's name after this prefix, so they never take one of the player's.
inline constexpr const char *SLOT_PREFIX = "swofty_";
inline constexpr size_t MAX_SLOT_NAME = 32;
} // namespace career

struct SlotSites {
    uintptr_t malloc = 0, free = 0, save = 0, load_params = 0, start_game = 0;
};

// The game slot for a std slot name (a-z, 0-9, _ and -, up to MAX_SLOT_NAME), or empty when the name is not one.
std::string slot_for(std::string_view name);

// The game's SaveSlot(handler, slot, career, no delegate): it starts the save and writes the file on its own. refused
// unless the handler is idle; the caller watches HANDLER_SAVE_STATE go back to 0.
Status start_save(Platform &p, const SlotSites &s, uintptr_t handler, const std::string &slot);

// The game's LoadGame path: GameStartParams_InitLoad then GameFlow_StartGame on `world`; the load runs on its own.
Status start_load(Platform &p, const SlotSites &s, uintptr_t world, const std::string &slot);

struct CareerSites {
    uintptr_t export_image = 0, release_cache = 0, load_image = 0, on_load_failed = 0, rebuild_cache = 0, malloc = 0, free = 0;
};

// The live career database's bytes. busy while another thread holds the lock (a save, load or import). The image the
// game's export hands back (a TUniquePtr<TArray<uint8>>, both in FMemory) is freed through `free` (FMemory::Free) once
// copied, its data first; with no `free` it is left allocated.
Status export_career(Platform &p, const CareerSites &s, uintptr_t handler, std::string *bytes);

// Replaces the live career database with `bytes` (one SQLite image). failed when the game's LoadImage refuses it, after
// the game's own failure step has put the career back. The game keeps the image, so it is handed over in FMemory
// (`malloc` and `free`).
Status import_career(Platform &p, const CareerSites &s, uintptr_t handler, const void *bytes, size_t size);

} // namespace f1m
