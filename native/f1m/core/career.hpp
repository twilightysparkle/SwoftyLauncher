#pragma once
#include <cstddef>
#include <cstdint>
#include <filesystem>
#include <functional>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "database.hpp"
#include "platform.hpp"
#include "status.hpp"
#include "ue.hpp"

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
// career.slots: the handler's save state (0 idle, 1 writing "autosave", 2 writing another slot, 3 and 4 loading), the save kind of a
// career, FGameStartParams (its size and the FStrings in it), FString and TOptional<FString>.
inline constexpr uintptr_t HANDLER_SAVE_STATE = 0x230;
inline constexpr uint8_t SAVE_STATE_AUTOSAVE = 1, SAVE_STATE_SLOT = 2;
// The handler's career save object, the holder of its CareerID (an FString), the delegate SaveSlot runs before it
// exports (its instance, then its size) and whether the game may write "autosave".
inline constexpr uintptr_t HANDLER_SAVE = 0x38, HANDLER_NAME = 0x78, NAME_STRING = 0x38, HANDLER_SAVE_STEP = 0x148,
                           HANDLER_AUTOSAVE = 0x24e;
// How many autosaves were asked for since the handler's tick last started one (career.slots.autosave_request counts up).
inline constexpr uintptr_t HANDLER_AUTOSAVE_REQUESTS = 0x244;
// Whether the game lets the player save. In a race weekend 0x22fa110 sets it by the test the step before a save makes
// itself: with it 0 the step writes no Save_Weekend row.
inline constexpr uintptr_t HANDLER_MAY_SAVE = 0x24d;
// The delegate instance's ExecuteIfSafe in its vtable.
inline constexpr uintptr_t DELEGATE_EXECUTE = 0x50;
// The database manager's in-memory file store: its TMap of TSharedPtr<TArray<uint8>> by name.
inline constexpr uintptr_t DBM_STORE = 0x1c0, STORE_FILES = 0x8, FILE_SIZE = 0x28, MAP_NUM = 0x8, MAP_BITS = 0x10,
                           MAP_BITS_HEAP = 0x20;
inline constexpr int32_t MAX_STORE_FILES = 4096;
// The database manager's TMap<FName, multicast delegate>: who listens for changes of a table, by its name. LISTENER is an
// element's size, LISTENER_CALLS where its delegate is.
inline constexpr uintptr_t DBM_LISTENERS = 0x70, LISTENER = 0x28, LISTENER_CALLS = 0x8;
// The sizes of the save object's two backup images.
inline constexpr uintptr_t SAVE_BACKUPS[] = {0x278, 0x288};
inline constexpr uint8_t STATE_LAST_SAVE = 2;
inline constexpr uintptr_t SAVE_KIND_CAREER = 0;
inline constexpr size_t START_PARAMS_SIZE = 0x650;
inline constexpr uintptr_t START_PARAMS_STRINGS[] = {0x600, 0x610, 0x630};
inline constexpr size_t FSTRING_SIZE = 0x10, OPTIONAL_STRING_SIZE = 0x18, OPTIONAL_SET = 0x10, DELEGATE_SIZE = 0x20;
// std-owned slots are the std's name after this prefix, so they never take one of the player's.
inline constexpr const char *SLOT_PREFIX = "swofty_";
// The slot names of the multiplayer rooms begin with this.
inline constexpr std::string_view ROOM_SLOTS = "mp-";
inline constexpr size_t MAX_SLOT_NAME = 32;
} // namespace career

struct SlotSites {
    uintptr_t malloc = 0, free = 0, save = 0, load_params = 0, start_game = 0;
};

// The game slot for a std slot name (a-z, 0-9, _ and -, up to MAX_SLOT_NAME), or empty when the name is not one.
std::string slot_for(std::string_view name);
// The slot `name` of the addon `addon`, which no other addon and no room reaches; empty also for a name that begins with
// mp-, as the rooms' do.
std::string slot_for(std::string_view name, const std::string &addon);

// busy: the game writes or loads a save. asked: it has an autosave to start, which it tries every tick and may fail to for as
// long as it likes. With autosaves off it keeps the ones asked for and never starts them, so they are no.
enum class Saving { no, asked, busy };
Saving saving(Platform &p, uintptr_t handler);

// The game's SaveSlot(handler, slot, career, no delegate): it starts the save and writes the file on its own. refused
// unless the handler is idle; the caller watches HANDLER_SAVE_STATE go back to 0.
Status start_save(Platform &p, const SlotSites &s, uintptr_t handler, const std::string &slot);

// The game's LoadGame path: GameStartParams_InitLoad then GameFlow_StartGame on `world`; the load runs on its own.
Status start_load(Platform &p, const SlotSites &s, uintptr_t world, const std::string &slot);

struct CareerSites {
    uintptr_t export_image = 0, release_cache = 0, load_image = 0, on_load_failed = 0, rebuild_cache = 0, malloc = 0, free = 0;
    uintptr_t image_take = 0, save_refresh = 0, save_to_memory = 0;
};

// The live career database's bytes. busy while another thread holds the lock (a save, load or import). The image the
// game's export hands back (a TUniquePtr<TArray<uint8>>, both in FMemory) is freed through `free` (FMemory::Free) once
// copied, its data first; with no `free` it is left allocated. The delegate SaveSlot runs first runs here too: in a race
// weekend it writes the session into the Save_ tables, in the career it clears them. busy while the game saves or loads.
Status export_career(Platform &p, const CareerSites &s, uintptr_t handler, std::string *bytes);

// What an export in a race weekend says of it. Not `known` when the game's state does not read.
struct ExportStage {
    bool known = false, weekend = false;
    // The stage the game is in (EWeekendStage), and whether the exported Save_Weekend row is of it.
    std::optional<int64_t> stage;
    bool carried = false;
};

// "" when not known, "null" outside a weekend, else {"stage", "carried"}.
std::string stage_json(const ExportStage &s);

// Reads `s.carried` for an export about to be made on `handler`.
void read_carried(Platform &p, uintptr_t handler, ExportStage *s);

// Replaces the live career database with `bytes` (one SQLite image). failed when the game's LoadImage refuses it, with the
// career it had put back (the game's own failure step loads the database of a new game instead). LoadImage keeps the
// image in the database manager's file store, so it is handed over in FMemory and taken out again after. busy while the
// game saves or loads. `career_id`, when given, becomes the running career's CareerID, which the image does not hold. `lost`,
// when given, is set once the career from before could not be put back: the database is then not the player's. `changed`,
// when given, takes how the two careers differ, and an import whose difference does not read is refused with nothing done.
Status import_career(Platform &p, const CareerSites &s, uintptr_t handler, const void *bytes, size_t size,
                     const std::string &career_id = {}, bool *lost = nullptr, TablesDiffer *changed = nullptr);

// Tells the game's screens that `tables` changed, each through the game's own notice (`notice`: career.table_notice, which
// takes {database manager, event manager} and the table's FName). The game sends these itself, from the database manager's
// tick, for what its SQLite connection wrote; LoadImage copies a database in below that, so nothing is noted and the
// screens keep what they showed. Only after a whole import, with the handler's lock given back, no days advancing and no
// save running. A listener may read, for the career is complete, and what it writes is noted and told by the game's next
// tick. `told` counts the tables anyone listens for.
Status tell_tables(Platform &p, uintptr_t notice, const Reflection &r, uintptr_t dbm, uintptr_t events,
                   const std::vector<std::string> &tables, int *told);

// `bytes` as the save file the game would write for that career, in `file`; the running career is what it was after.
// SaveSlot cannot make it: its delegate writes the running session into the image first. The image does go through the
// database manager, for the save's description comes from there and the game picks the level to load by it. The save's
// CareerID is `career_id`, or the running career's when that is empty: the image holds none.
Status career_to_save(Platform &p, const CareerSites &s, uintptr_t handler, const void *bytes, size_t size, std::string *file,
                      const std::string &career_id = {}, bool *lost = nullptr);

// The running career as the save file the game would write for it now, its session in a race weekend included. Nothing is
// loaded for it. The career's two older copies are left out.
Status running_to_save(Platform &p, const CareerSites &s, uintptr_t handler, std::string *file);

// 32 hex digits, as the game makes a CareerID.
bool valid_career_id(std::string_view id);
// The CareerID of the career `handler` holds; empty when it does not read.
std::string running_career_id(Platform &p, uintptr_t handler);

// What the caller of an import says about its career: its CareerID, and whether this player owns it, so that the game
// autosaves it as their own. `own` counts only with a career.
struct ImportAs {
    std::string career;
    bool own = false;
    // The addon that asked for it: the running career is backed up under its name first, and the game autosaves the new one
    // as any other. Empty for a multiplayer room's own calls, which keep the player's autosave instead (AutosaveCopy).
    std::string backup_for = {};
    // Whose last export an import in place compares the running career with.
    std::string by = {};
    bool owned() const { return own && !career.empty(); }
    // Whether it is somebody else's career, which must not reach the player's autosave.
    bool received() const { return !owned() && backup_for.empty(); }
};

// Frees the images the game's own loads left in the database manager's file store; nothing when the handler is busy.
void drop_loaded(Platform &p, const CareerSites &s, uintptr_t handler);

// The career a save file holds, from the description in front of its databases.
struct SaveId {
    std::string career;
    int64_t day = 0;
};

// Nothing when `file` is not a whole career save: another file, or one the game had not finished writing.
std::optional<SaveId> read_save_id(const std::string &file);

// The only writer of the game's "autosave" flag (HANDLER_AUTOSAVE). Two reasons keep it off, alone or together: the
// career in the game was received, or its running session shows the host's. Each lasts while its career's save object is
// the handler's, and the flag goes back on only when none is left. Every call takes the save handler the game has now, 0
// when it has none: then nothing is written until it has one. Game thread only.
class AutosaveHold {
public:
    // Whether there is anything for tick() to do.
    bool active() const { return received_.on || live_.on || was_on_ || check_; }
    // Whether the career in the game is held as one that is not the player's own.
    bool foreign() const { return received_.on; }
    // Whether autosaves are kept off now, for either reason.
    bool held() const { return received_.on || live_.on; }
    // The career that `loading` brings in, or that went in just now, is a received one.
    void received(Platform &p, uintptr_t handler, bool loading);
    // The session of the career that runs now shows the host's. False when there is no handler to hold.
    bool live(Platform &p, uintptr_t handler);
    // A received career's load failed: the career from before is the player's again, unless it was received too.
    void load_failed(Platform &p, uintptr_t handler);
    // The player owns the career that runs now, so autosaves are on, unless its session shows the host's. Returns as tick().
    bool owned(Platform &p, uintptr_t handler);
    // Each engine tick. The game sets the flag itself for a career it loads. True when the career whose session showed the
    // host's is gone. `menu`: the game is in its main menu, with or without a save handler, so no career is left to hold.
    // `stands`: the career in the game is loaded and stands still, so its CareerID is its own: another one than the held
    // career's ends the hold. A save object can come back at the address of the one before, and a new handler has another
    // one for the same career, so its address alone tells neither.
    bool tick(Platform &p, uintptr_t handler, bool loading, bool menu = false, bool stands = false);
    // Once after a hold ended, over a career that stands still: autosaves that were on before it and are off are put on.
    // True when that was needed.
    bool confirm(Platform &p, uintptr_t handler);

private:
    struct Reason {
        bool on = false;
        // The career's save object; 0 until its load is over.
        uintptr_t save = 0;
    };
    // The reasons go over to a new handler, which has a save object of its own.
    void follow(uintptr_t handler, uintptr_t save, bool loading);
    void settle(Platform &p, uint8_t on);
    void same_career(Platform &p, uintptr_t handler);
    Reason received_, live_;
    uintptr_t handler_ = 0, before_ = 0;
    // The held career's CareerID, from when it first stood still. Not learned after a new handler took over before that:
    // the career there may be another one.
    std::string career_;
    bool moved_ = false;
    bool was_on_ = false;
    // Whether a hold that found autosaves on has ended and confirm() has not looked yet.
    bool check_ = false;
};

// The player's own autosave around a load of a received career. The game's load turns autosaves on (0x2165e10) and
// writes the loaded career to "autosave" (0x12886010 calls 0x2161e90) before it opens the level, all inside one engine
// tick, so its flag cannot stop that write. The level opens once the write is done. All it knows is on disk, in `dir`:
// autosave.keep is the copy, with the original's time, and autosave.room says which career was received and whether
// there was an autosave. The game can end at any moment and the next start puts the autosave back.
class AutosaveCopy {
public:
    AutosaveCopy(std::filesystem::path saves, std::filesystem::path dir) : saves_(std::move(saves)), dir_(std::move(dir)) {}
    // Copies the autosave before `received` (a save file) loads. A copy still there goes back first; when it cannot, it
    // stays and this fails.
    Status take(const std::string &received) const;
    // Puts the copy back unless the autosave is a whole save of another career that is newer than the copy, then removes
    // the copy. With no autosave before, the received career moves to autosave.received. `over` false leaves the copy in
    // place: the load may still write.
    Status put_back(bool over, bool *changed) const;
    // Before a career the player owns goes in and the game autosaves it: a copy still there goes back, then an autosave
    // of any other career than `career` is copied to autosave-before-room-<its CareerID>.sav. One file a career, replaced
    // only by a later save of that same career; the oldest go when there are more than MAX_OLD.
    Status keep_old(const std::string &career) const;

    static constexpr size_t MAX_OLD = 8;

    // The autosave and its time; nothing in `file` when there is none.
    Status read(std::optional<std::string> *file, std::filesystem::file_time_type *time) const;

private:
    std::filesystem::path saves_, dir_;
};

// The running career's save file, kept before an addon puts another career in its place: <UTC time>-before-addon-<kind>-
// <addon id>.sav in the launcher's folder of career backups. The first copy of a game start is `first`, the first of any
// other career in the same start `career`, and the rest `again`. Only files of these names are ever removed.
class CareerBackups {
public:
    static constexpr const char *FIRST = "first", *CAREER = "career", *AGAIN = "again";
    // How many of each kind stay, the newest ones: a start has one `first`.
    static constexpr size_t STARTS = 10, CAREERS = 8, AGAINS = 4;
    // What has to be free on the disk besides the file.
    static constexpr uint64_t SPARE = uint64_t(64) << 20;

    // Begins a game start. `space`, for the tests: the bytes free where `dir` is.
    void set(std::filesystem::path dir, std::function<uint64_t(const std::filesystem::path &)> space = {});
    // Whether this start has copied the autosave that was written at `time`.
    bool has_autosave(std::filesystem::file_time_type time) const { return autosave_ == time; }
    void took_autosave(std::filesystem::file_time_type time) { autosave_ = time; }
    // Writes the copy, flushed to the disk, and then removes what is too old. `name` is the file's.
    Status keep(const std::string &file, const std::string &career, const std::string &addon, int64_t now, std::string *name);

private:
    void prune(const std::string &written) const;
    std::filesystem::path dir_;
    std::function<uint64_t(const std::filesystem::path &)> space_;
    // This start's first copy, and the careers it has a copy of.
    std::string first_;
    std::set<std::string> careers_;
    std::optional<std::filesystem::file_time_type> autosave_;
};

void remove_slot(const std::filesystem::path &saves, const std::string &slot);

// Writes `file` as <saves>/<slot>.sav: under a temporary name, flushed, then renamed over it.
Status write_slot(const std::filesystem::path &saves, const std::string &slot, const std::string &file);

} // namespace f1m
