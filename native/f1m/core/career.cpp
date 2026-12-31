#include "career.hpp"
#include "crash.hpp"

#include <algorithm>
#include <array>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <sstream>
#include <system_error>
#include <vector>

#ifdef _WIN32
#include <io.h>
#else
#include <unistd.h>
#endif

#include "paths.hpp"

namespace f1m {

namespace {

// TArray<uint8>.
struct ByteArray {
    uint8_t *data;
    int32_t num, max;
};

const char SQLITE_MAGIC[16] = {'S', 'Q', 'L', 'i', 't', 'e', ' ', 'f', 'o', 'r', 'm', 'a', 't', ' ', '3', '\0'};

// Frees what is left of a TUniquePtr<TArray<uint8>> as its destructor would: the data, when the array still has it, then
// the array.
void free_image(Platform &p, const CareerSites &s, ByteArray *image)
{
    ByteArray arr{};
    uintptr_t ret = 0;
    if (!image || !p.read(reinterpret_cast<uintptr_t>(image), &arr, sizeof arr))
        return;
    if (arr.data)
        p.call(s.free, reinterpret_cast<uintptr_t>(arr.data), 0, 0, &ret);
    p.call(s.free, reinterpret_cast<uintptr_t>(image), 0, 0, &ret);
}

// The image as the game's own import has it, in FMemory: LoadImage moves the data into the database manager's file store,
// which frees it with FMemory::Free when the manager goes away.
bool game_image(Platform &p, const CareerSites &s, const void *bytes, size_t size, ByteArray **out)
{
    crash::Writing writing("career");
    uintptr_t data = 0, image = 0, ret = 0;
    if (!p.call(s.malloc, size, 0, 0, &data) || !data)
        return false;
    ByteArray arr{reinterpret_cast<uint8_t *>(data), static_cast<int32_t>(size), static_cast<int32_t>(size)};
    if (p.write(data, bytes, size) && p.call(s.malloc, sizeof arr, 0, 0, &image) && image) {
        if (p.write(image, &arr, sizeof arr)) {
            *out = reinterpret_cast<ByteArray *>(image);
            return true;
        }
        p.call(s.free, image, 0, 0, &ret);
    }
    p.call(s.free, data, 0, 0, &ret);
    return false;
}

// Takes the files LoadImage left out of the store: it gives each image a new temporary name and never removes it, the
// game's own loads included, so every import would keep a whole image. The game takes a file out only when nothing has it
// open.
void drop_stored(Platform &p, const CareerSites &s, uintptr_t dbm)
{
    uintptr_t store = 0, files = 0, bits = 0, ret = 0;
    int32_t num = 0;
    if (!p.get(dbm + career::DBM_STORE, &store) || !store)
        return;
    uintptr_t map = store + career::STORE_FILES;
    if (!p.get(map, &files) || !files || !p.get(map + career::MAP_NUM, &num) || num < 0 || num > career::MAX_STORE_FILES ||
        !p.get(map + career::MAP_BITS_HEAP, &bits))
        return;
    bits = bits ? bits : map + career::MAP_BITS;
    // An entry goes away with its key, so the names are copies.
    std::vector<std::u16string> names;
    for (int32_t i = 0; i < num; i++) {
        uint32_t used = 0;
        ByteArray key{};
        if (!p.get(bits + static_cast<uintptr_t>(i / 32) * 4, &used) || !(used >> (i % 32) & 1) ||
            !p.read(files + static_cast<uintptr_t>(i) * career::FILE_SIZE, &key, sizeof key) || !key.data || key.num < 5 ||
            key.num > 1024)
            continue;
        std::u16string name(static_cast<size_t>(key.num), 0);
        if (p.read(reinterpret_cast<uintptr_t>(key.data), name.data(), name.size() * sizeof(char16_t)) &&
            name.compare(name.size() - 5, 4, u".tmp") == 0)
            names.push_back(std::move(name));
    }
    for (auto &name : names) {
        int32_t n = static_cast<int32_t>(name.size());
        ByteArray key{reinterpret_cast<uint8_t *>(name.data()), n, n};
        ByteArray *taken = nullptr;
        if (p.call(s.image_take, store, reinterpret_cast<uintptr_t>(&taken), reinterpret_cast<uintptr_t>(&key), &ret))
            free_image(p, s, taken);
    }
}

Status check_image(const void *bytes, size_t size)
{
    if (!bytes || size < sizeof SQLITE_MAGIC || std::memcmp(bytes, SQLITE_MAGIC, sizeof SQLITE_MAGIC))
        return Status::refused("the bytes are not an SQLite database image");
    if (size > career::MAX_IMAGE)
        return Status::refused("the image is larger than " + std::to_string(career::MAX_IMAGE) + " bytes");
    return Status::good();
}

Status locked_out() { return Status::busy("the save handler is busy (a save, load or import holds its lock)"); }

// The handler's database manager, with the handler's lock taken. The save state is the game's own test for a save or load
// under way, which runs on past the lock.
Status open_career(Platform &p, uintptr_t handler, uintptr_t *dbm)
{
    uint8_t state = 0;
    if (!handler || !p.get(handler + career::HANDLER_DBM, dbm) || !*dbm)
        return Status::busy("no career is loaded (the save handler has no database manager)");
    if (!p.get(handler + career::HANDLER_SAVE_STATE, &state) || state != 0)
        return Status::busy(state > career::STATE_LAST_SAVE ? "the game is loading" : "the game is saving");
    return p.try_lock(handler + career::HANDLER_LOCK) ? Status::good() : locked_out();
}

// `text`, its closing zero included, as an FString in the game's memory, so the game may free it.
bool game_string(Platform &p, uintptr_t malloc_at, uintptr_t free_at, const std::u16string &text, ByteArray *out)
{
    crash::Writing writing("career");
    *out = {};
    if (text.empty())
        return true;
    size_t size = text.size() * sizeof(char16_t);
    uintptr_t data = 0, ret = 0;
    if (!p.call(malloc_at, size, 8, 0, &data) || !data)
        return false;
    int32_t num = static_cast<int32_t>(text.size());
    *out = {reinterpret_cast<uint8_t *>(data), num, num};
    if (p.write(data, text.data(), size))
        return true;
    p.call(free_at, data, 0, 0, &ret);
    *out = {};
    return false;
}

std::u16string widen(const std::string &ascii)
{
    std::u16string text(ascii.begin(), ascii.end());
    text.push_back(u'\0');
    return text;
}

bool read_string(Platform &p, uintptr_t from, std::u16string *text)
{
    ByteArray str{};
    if (!p.read(from, &str, sizeof str) || str.num < 0 || str.num > 4096 || (str.num && !str.data))
        return false;
    text->assign(static_cast<size_t>(str.num), u'\0');
    return text->empty() || p.read(reinterpret_cast<uintptr_t>(str.data), text->data(), text->size() * sizeof(char16_t));
}

Status run_save_step(Platform &p, uintptr_t handler)
{
    uintptr_t step = 0, vtable = 0, run = 0, ret = 0;
    int32_t size = 0;
    if (!p.get(handler + career::HANDLER_SAVE_STEP + 8, &size) || size == 0 ||
        !p.get(handler + career::HANDLER_SAVE_STEP, &step) || !step)
        return Status::good();
    if (!p.get(step, &vtable) || !p.get(vtable + career::DELEGATE_EXECUTE, &run) || !p.call(run, step, 0, 0, &ret))
        return Status::failed("the game's step before a save faulted");
    return Status::good();
}

Status export_image(Platform &p, const CareerSites &s, uintptr_t dbm, ByteArray **image)
{
    uintptr_t ret = 0;
    if (!p.call(s.export_image, dbm, reinterpret_cast<uintptr_t>(image), 0, &ret))
        return Status::failed("the game's export faulted");
    return *image ? Status::good() : Status::failed("the game's export gave no image");
}

Status copy_out(Platform &p, const ByteArray &arr, const std::string &what, std::string *bytes)
{
    if (arr.num <= 0 || !arr.data || static_cast<size_t>(arr.num) > career::MAX_IMAGE)
        return Status::failed(what + " gave an image of " + std::to_string(arr.num) + " bytes");
    bytes->resize(static_cast<size_t>(arr.num));
    if (p.read(reinterpret_cast<uintptr_t>(arr.data), bytes->data(), bytes->size()))
        return Status::good();
    bytes->clear();
    return Status::failed(what + " does not read");
}

// The game fills its save object from the database manager and frees the CareerID it is given, so it gets a copy.
bool refresh_save(Platform &p, const CareerSites &s, uintptr_t save, uintptr_t dbm, const std::u16string &career_id)
{
    ByteArray id{};
    uintptr_t ret = 0;
    return game_string(p, s.malloc, s.free, career_id, &id) &&
           p.call(s.save_refresh, save, dbm, reinterpret_cast<uintptr_t>(&id), &ret);
}

// The save object as the game writes it to a file, without the career's two older copies.
Status write_save(Platform &p, const CareerSites &s, uintptr_t save, const std::string &what, std::string *file)
{
    uintptr_t ret = 0;
    ByteArray out{};
    std::array<int32_t, 2> backups{};
    for (size_t i = 0; i < backups.size(); i++) {
        p.get(save + career::SAVE_BACKUPS[i], &backups[i]);
        p.put<int32_t>(save + career::SAVE_BACKUPS[i], 0);
    }
    Status st = Status::good();
    if (!p.call(s.save_to_memory, save, reinterpret_cast<uintptr_t>(&out), 0, &ret) || !(ret & 0xff))
        st = Status::failed("the game did not make a save file of " + what);
    for (size_t i = 0; i < backups.size(); i++)
        p.put<int32_t>(save + career::SAVE_BACKUPS[i], backups[i]);
    if (st.ok())
        st = copy_out(p, out, "the game's save file", file);
    if (st.ok() && file->compare(0, 4, "GVAS") != 0)
        st = Status::failed("the game's save file is not one");
    if (out.data)
        p.call(s.free, reinterpret_cast<uintptr_t>(out.data), 0, 0, &ret);
    return st;
}

Status compare_running(Platform &p, const ByteArray *running, std::string_view received, TablesDiffer *changed)
{
    ByteArray arr{};
    std::string bytes;
    if (!p.read(reinterpret_cast<uintptr_t>(running), &arr, sizeof arr))
        return Status::failed("the game's export gave no image");
    if (Status st = copy_out(p, arr, "the game's export", &bytes); !st.ok())
        return st;
    *changed = compare_tables(bytes, received);
    return changed->read ? Status::good() : Status::refused("what the import changes is not known: " + changed->why);
}

// ReleaseCache, LoadImage and RebuildCache as SaveGameHandler_ImportCareer runs them. The array stays the caller's.
Status load_image(Platform &p, const CareerSites &s, uintptr_t dbm, ByteArray *image)
{
    uintptr_t ret = 0;
    if (!p.call(s.release_cache, dbm, 0, 0, &ret))
        return Status::failed("the game's ReleaseCache faulted");
    Status st = Status::good();
    if (!p.call(s.load_image, dbm, reinterpret_cast<uintptr_t>(&image), 0, &ret))
        st = Status::failed("the game's LoadImage faulted");
    else if (!(ret & 0xff))
        st = Status::failed("the game's LoadImage refused the image");
    drop_stored(p, s, dbm);
    if (!p.call(s.rebuild_cache, dbm, 0, 0, &ret) && st.ok())
        st = Status::failed("the game's RebuildCache faulted");
    return st;
}

// The career from before an import, or when even that does not load the game's own failure step.
void put_back(Platform &p, const CareerSites &s, uintptr_t handler, uintptr_t dbm, ByteArray *before, Status *st, bool *lost)
{
    crash::Writing writing("career");
    if (load_image(p, s, dbm, before).ok()) {
        if (!st->ok())
            st->reason += "; the career is as it was";
        return;
    }
    if (lost)
        *lost = true;
    uintptr_t ret = 0;
    p.call(s.release_cache, dbm, 0, 0, &ret);
    p.call(s.on_load_failed, dbm, 0, 0, &ret);
    p.put<uint8_t>(handler + career::HANDLER_LOADED, 0);
    p.call(s.rebuild_cache, dbm, 0, 0, &ret);
    *st = Status::failed((st->ok() ? std::string() : st->reason + "; ") + "the career from before did not load again");
}

} // namespace

Status export_career(Platform &p, const CareerSites &s, uintptr_t handler, std::string *bytes)
{
    uintptr_t dbm = 0;
    if (Status st = open_career(p, handler, &dbm); !st.ok())
        return st;
    ByteArray *image = nullptr;
    Status st = run_save_step(p, handler);
    if (st.ok())
        st = export_image(p, s, dbm, &image);
    ByteArray arr{};
    if (st.ok() && !p.read(reinterpret_cast<uintptr_t>(image), &arr, sizeof arr))
        st = Status::failed("the game's export gave no image");
    if (st.ok())
        st = copy_out(p, arr, "the game's export", bytes);
    if (s.free)
        free_image(p, s, image);
    p.unlock(handler + career::HANDLER_LOCK);
    return st;
}

std::string stage_json(const ExportStage &s)
{
    if (!s.known)
        return {};
    if (!s.weekend)
        return "null";
    return "{\"stage\":" + (s.stage ? std::to_string(*s.stage) : std::string("null")) +
           ",\"carried\":" + (s.carried ? "true}" : "false}");
}

void read_carried(Platform &p, uintptr_t handler, ExportStage *s)
{
    uint8_t may = 0;
    int32_t bound = 0;
    s->known = p.get(handler + career::HANDLER_MAY_SAVE, &may) && p.get(handler + career::HANDLER_SAVE_STEP + 8, &bound);
    s->carried = s->known && s->weekend && s->stage && may != 0 && bound != 0;
}

Status import_career(Platform &p, const CareerSites &s, uintptr_t handler, const void *bytes, size_t size,
                     const std::string &career_id, bool *lost, TablesDiffer *changed)
{
    crash::Writing writing("career");
    uintptr_t dbm = 0;
    if (Status st = check_image(bytes, size); !st.ok())
        return st;
    if (Status st = open_career(p, handler, &dbm); !st.ok())
        return st;
    ByteArray *image = nullptr, *before = nullptr;
    Status st = export_image(p, s, dbm, &before);
    if (st.ok() && changed)
        st = compare_running(p, before, {static_cast<const char *>(bytes), size}, changed);
    if (st.ok() && !game_image(p, s, bytes, size, &image))
        st = Status::failed("the game's FMemory::Malloc did not give the image memory");
    // The id is ready before the career goes in, for nothing may fail after it.
    ByteArray id{}, old{};
    uintptr_t name = 0, ret = 0;
    if (st.ok() && !career_id.empty() &&
        (!p.get(handler + career::HANDLER_NAME, &name) || !name || !p.read(name + career::NAME_STRING, &old, sizeof old) ||
         !game_string(p, s.malloc, s.free, widen(career_id), &id)))
        st = Status::failed("the game's career id does not take the received career's");
    if (st.ok()) {
        st = load_image(p, s, dbm, image);
        if (!st.ok())
            put_back(p, s, handler, dbm, before, &st, lost);
    }
    if (st.ok() && id.data && p.write(name + career::NAME_STRING, &id, sizeof id))
        id = old;
    if (id.data)
        p.call(s.free, reinterpret_cast<uintptr_t>(id.data), 0, 0, &ret);
    free_image(p, s, image);
    free_image(p, s, before);
    p.unlock(handler + career::HANDLER_LOCK);
    return st;
}

// Two names of the game's are the same whatever their case, and it keeps the spelling it saw first.
static bool same_name(std::string_view a, std::string_view b)
{
    auto lower = [](char c) { return c >= 'A' && c <= 'Z' ? static_cast<char>(c + ('a' - 'A')) : c; };
    return a.size() == b.size() &&
           std::equal(a.begin(), a.end(), b.begin(), [&](char x, char y) { return lower(x) == lower(y); });
}

Status tell_tables(Platform &p, uintptr_t notice, const Reflection &r, uintptr_t dbm, uintptr_t events,
                   const std::vector<std::string> &tables, int *told)
{
    *told = 0;
    SoftMap listeners;
    listeners.stride = career::LISTENER;
    listeners.value = career::LISTENER_CALLS;
    auto entries = r.map_entries(dbm + career::DBM_LISTENERS, listeners);
    if (!entries)
        return Status::failed("the screens' table listeners do not read");
    // A listener may add one, which moves the map, so the names are copies and the game looks each one up again.
    std::vector<std::array<uint32_t, 2>> names;
    for (const auto &e : *entries) {
        std::array<uint32_t, 2> name{};
        if (!p.read(e.value - career::LISTENER_CALLS, name.data(), sizeof name))
            return Status::failed("a table listener's name does not read");
        const std::string listened = r.name(name[0], name[1]);
        if (std::any_of(tables.begin(), tables.end(), [&](const std::string &t) { return same_name(t, listened); }))
            names.push_back(name);
    }
    for (auto &name : names) {
        std::array<uintptr_t, 2> to{dbm, events};
        uintptr_t ret = 0;
        if (!p.call(notice, reinterpret_cast<uintptr_t>(to.data()), reinterpret_cast<uintptr_t>(name.data()), 0, &ret))
            return Status::failed("the game's notice of " + r.name(name[0], name[1]) + " faulted");
        ++*told;
    }
    return Status::good();
}

Status career_to_save(Platform &p, const CareerSites &s, uintptr_t handler, const void *bytes, size_t size, std::string *file,
                      const std::string &career_id, bool *lost)
{
    crash::Writing writing("career");
    uintptr_t dbm = 0, save = 0, name = 0;
    if (Status st = check_image(bytes, size); !st.ok())
        return st;
    if (Status st = open_career(p, handler, &dbm); !st.ok())
        return st;
    ByteArray *image = nullptr, *before = nullptr;
    Status st = Status::good();
    if (!p.get(handler + career::HANDLER_SAVE, &save) || !save || !p.get(handler + career::HANDLER_NAME, &name) || !name)
        st = Status::busy("no career is loaded (the save handler has no save)");
    if (st.ok())
        st = export_image(p, s, dbm, &before);
    if (st.ok() && !game_image(p, s, bytes, size, &image))
        st = Status::failed("the game's FMemory::Malloc did not give the image memory");
    if (st.ok()) {
        std::u16string running;
        bool named = read_string(p, name + career::NAME_STRING, &running);
        auto refresh = [&](const std::u16string &text) { return named && refresh_save(p, s, save, dbm, text); };
        st = load_image(p, s, dbm, image);
        if (st.ok() && !refresh(career_id.empty() ? running : widen(career_id)))
            st = Status::failed("the game's save of the received career faulted");
        if (st.ok())
            st = write_save(p, s, save, "the received career", file);
        // A good save file replaces the running career whether or not that one came back.
        Status back = st;
        put_back(p, s, handler, dbm, before, &back, lost);
        refresh(running);
        if (!st.ok())
            st = back;
    }
    free_image(p, s, image);
    free_image(p, s, before);
    p.unlock(handler + career::HANDLER_LOCK);
    if (!st.ok())
        file->clear();
    return st;
}

Status running_to_save(Platform &p, const CareerSites &s, uintptr_t handler, std::string *file)
{
    crash::Writing writing("career");
    uintptr_t dbm = 0, save = 0, name = 0;
    std::u16string running;
    file->clear();
    if (Status st = open_career(p, handler, &dbm); !st.ok())
        return st;
    Status st = Status::good();
    if (!p.get(handler + career::HANDLER_SAVE, &save) || !save || !p.get(handler + career::HANDLER_NAME, &name) || !name ||
        !read_string(p, name + career::NAME_STRING, &running))
        st = Status::busy("no career is loaded (the save handler has no save)");
    if (st.ok())
        st = run_save_step(p, handler);
    if (st.ok() && !refresh_save(p, s, save, dbm, running))
        st = Status::failed("the game's save of the running career faulted");
    if (st.ok())
        st = write_save(p, s, save, "the running career", file);
    p.unlock(handler + career::HANDLER_LOCK);
    if (!st.ok())
        file->clear();
    return st;
}

void drop_loaded(Platform &p, const CareerSites &s, uintptr_t handler)
{
    uintptr_t dbm = 0;
    if (!open_career(p, handler, &dbm).ok())
        return;
    drop_stored(p, s, dbm);
    p.unlock(handler + career::HANDLER_LOCK);
}

namespace {

constexpr size_t MAX_SAVE = 256u << 20;
constexpr const char *AUTOSAVE_FILE = "autosave.sav";
constexpr const char *COPY_FILE = "autosave.keep";
constexpr const char *ROOM_FILE = "autosave.room";
constexpr const char *RECEIVED_FILE = "autosave.received";
constexpr const char *OLD_PREFIX = "autosave-before-room-";

// Writes `bytes` to <to>.tmp, flushes them to the disk, gives the file `time`, then renames it over `to`.
Status write_whole(const std::filesystem::path &to, const std::string &bytes, const std::filesystem::file_time_type *time)
{
    std::error_code ec;
    std::filesystem::create_directories(to.parent_path(), ec);
    auto tmp = to;
    tmp += ".tmp";
#ifdef _WIN32
    std::FILE *f = _wfopen(tmp.c_str(), L"wb");
#else
    std::FILE *f = std::fopen(tmp.c_str(), "wb");
#endif
    if (!f)
        return Status::failed("the file did not open");
    bool ok = std::fwrite(bytes.data(), 1, bytes.size(), f) == bytes.size() && std::fflush(f) == 0;
#ifdef _WIN32
    ok = ok && _commit(_fileno(f)) == 0;
#else
    ok = ok && ::fsync(::fileno(f)) == 0;
#endif
    ok = std::fclose(f) == 0 && ok;
    Status st = ok ? Status::good() : Status::failed("the file did not write");
    if (ok && time) {
        std::filesystem::last_write_time(tmp, *time, ec);
        if (ec)
            st = Status::failed("the file did not take its time: " + ec.message());
    }
    if (st.ok()) {
        std::filesystem::rename(tmp, to, ec);
        if (ec)
            st = Status::failed("the file did not move into place: " + ec.message());
    }
    if (!st.ok())
        std::filesystem::remove(tmp, ec);
    return st;
}

std::string gvas_string(const char *s)
{
    int32_t n = static_cast<int32_t>(std::strlen(s)) + 1;
    return std::string(reinterpret_cast<const char *>(&n), sizeof n).append(s, static_cast<size_t>(n));
}

int32_t int_at(const std::string &file, size_t at)
{
    int32_t v = 0;
    std::memcpy(&v, file.data() + at, sizeof v);
    return v;
}

struct Room {
    SaveId id;
    bool kept = false;
};

std::optional<Room> read_room(const std::filesystem::path &file)
{
    auto text = read_file(file, 4096);
    Room r;
    std::string kept;
    if (!text || !(std::istringstream(*text) >> r.id.career >> r.id.day >> kept))
        return std::nullopt;
    r.kept = kept == "kept";
    return r;
}

} // namespace

std::optional<SaveId> read_save_id(const std::string &file)
{
    // A property is its name, type, int32 size, int32 index and one flag byte, then its value.
    constexpr size_t TAG = 9;
    auto value = [&](const char *name, const char *type, size_t size) {
        std::string head = gvas_string(name) + gvas_string(type);
        size_t at = file.find(head);
        return at == std::string::npos || file.size() - at < head.size() + TAG + size ? std::string::npos
                                                                                      : at + head.size() + TAG;
    };
    if (file.compare(0, 4, "GVAS") != 0)
        return std::nullopt;
    SaveId id;
    size_t career = value("CareerID", "StrProperty", 4), day = value("Day", "Int64Property", 8);
    if (career == std::string::npos || day == std::string::npos)
        return std::nullopt;
    int32_t len = int_at(file, career);
    if (len < 2 || len > 256 || file.size() - career - 4 < static_cast<size_t>(len))
        return std::nullopt;
    id.career = file.substr(career + 4, static_cast<size_t>(len) - 1);
    if (id.career.find_first_of(std::string(" \t\r\n\0", 5)) != std::string::npos)
        return std::nullopt;
    std::memcpy(&id.day, file.data() + day, sizeof id.day);
    // The properties end with None; 0, the stream's size and three database sizes follow, then the stream to the end.
    const std::string none = gvas_string("None");
    for (size_t at = file.find(none, std::max(career, day)); at != std::string::npos; at = file.find(none, at + 1)) {
        size_t tail = at + none.size();
        if (file.size() - tail < 20)
            return std::nullopt;
        int32_t size = int_at(file, tail + 4);
        if (int_at(file, tail) == 0 && size > 0 && file.size() - tail - 20 == static_cast<size_t>(size))
            return id;
    }
    return std::nullopt;
}

static bool read_autosave(Platform &p, uintptr_t handler, uintptr_t *save, uint8_t *on)
{
    return handler && p.get(handler + career::HANDLER_SAVE, save) && p.get(handler + career::HANDLER_AUTOSAVE, on);
}

void AutosaveHold::follow(uintptr_t handler, uintptr_t save, bool loading)
{
    if (handler == handler_)
        return;
    if (handler_ && held() && career_.empty() && !loading)
        moved_ = true;
    handler_ = handler;
    received_.save = loading ? 0 : save;
    live_ = {live_.on && !loading, save};
}

void AutosaveHold::same_career(Platform &p, uintptr_t handler)
{
    std::string id = held() ? running_career_id(p, handler) : std::string();
    if (id.empty())
        return;
    if (career_.empty() && !moved_)
        career_ = id;
    else if (!career_.empty() && career_ != id)
        received_ = live_ = {};
}

void AutosaveHold::settle(Platform &p, uint8_t on)
{
    crash::Writing writing("career");
    if (held()) {
        if (on && p.put<uint8_t>(handler_ + career::HANDLER_AUTOSAVE, 0))
            was_on_ = true;
        return;
    }
    if (!was_on_)
        return;
    check_ = true;
    if (on || p.put<uint8_t>(handler_ + career::HANDLER_AUTOSAVE, 1))
        was_on_ = false;
}

bool AutosaveHold::confirm(Platform &p, uintptr_t handler)
{
    crash::Writing writing("career");
    uintptr_t save = 0;
    uint8_t on = 0;
    if (!check_ || received_.on || live_.on || !read_autosave(p, handler, &save, &on) || !save)
        return false;
    check_ = false;
    return !on && p.put<uint8_t>(handler + career::HANDLER_AUTOSAVE, 1);
}

bool AutosaveHold::tick(Platform &p, uintptr_t handler, bool loading, bool menu, bool stands)
{
    uintptr_t save = 0;
    uint8_t on = 0;
    if (!active())
        return false;
    bool shown = live_.on;
    // Before the handler is read: the menu can have none, and the next career's may be a new one.
    if (menu && !loading)
        received_ = live_ = {};
    if (!read_autosave(p, handler, &save, &on))
        return shown && !live_.on;
    follow(handler, save, loading);
    if (loading)
        received_.save = 0;
    else if (!received_.save)
        received_.save = save;
    else if (received_.save != save)
        received_ = {};
    if (!live_.save)
        live_.save = save;
    else if (live_.save != save)
        live_ = {};
    if (stands && !loading)
        same_career(p, handler);
    settle(p, on);
    return shown && !live_.on;
}

void AutosaveHold::received(Platform &p, uintptr_t handler, bool loading)
{
    uintptr_t save = 0;
    uint8_t on = 0;
    before_ = 0;
    if (read_autosave(p, handler, &save, &on)) {
        follow(handler, save, false);
        if (!received_.on || (received_.save && received_.save != save))
            before_ = save;
    }
    received_ = {true, 0};
    career_.clear();
    moved_ = false;
    tick(p, handler, loading);
}

bool AutosaveHold::live(Platform &p, uintptr_t handler)
{
    uintptr_t save = 0;
    uint8_t on = 0;
    if (!read_autosave(p, handler, &save, &on) || !save)
        return live_.on;
    follow(handler, save, false);
    // One that lasts ends in tick(), when its career goes.
    if (!held()) {
        career_.clear();
        moved_ = false;
    }
    if (!live_.on)
        live_ = {true, save};
    settle(p, on);
    return true;
}

void AutosaveHold::load_failed(Platform &p, uintptr_t handler)
{
    uintptr_t save = 0;
    uint8_t on = 0;
    if (!received_.on || handler != handler_ || !read_autosave(p, handler, &save, &on) || !save || save != before_)
        return;
    received_ = {};
    settle(p, on);
}

bool AutosaveHold::owned(Platform &p, uintptr_t handler)
{
    received_ = {};
    career_.clear();
    moved_ = false;
    was_on_ = true;
    return tick(p, handler, true);
}

std::string running_career_id(Platform &p, uintptr_t handler)
{
    uintptr_t name = 0;
    std::u16string text;
    if (!handler || !p.get(handler + career::HANDLER_NAME, &name) || !name || !read_string(p, name + career::NAME_STRING, &text))
        return {};
    std::string id;
    for (char16_t c : text) {
        if (!c)
            break;
        id += c < 0x80 ? static_cast<char>(c) : '?';
    }
    return valid_career_id(id) ? id : std::string();
}

bool valid_career_id(std::string_view id)
{
    return id.size() == 32 && id.find_first_not_of("0123456789ABCDEFabcdef") == std::string_view::npos;
}

Status AutosaveCopy::read(std::optional<std::string> *file, std::filesystem::file_time_type *time) const
{
    std::error_code ec;
    auto autosave = saves_ / AUTOSAVE_FILE;
    file->reset();
    bool there = std::filesystem::exists(autosave, ec);
    if (ec)
        return Status::failed("the player's autosave does not read: " + ec.message());
    if (!there)
        return Status::good();
    *time = std::filesystem::last_write_time(autosave, ec);
    auto size = ec ? 0 : std::filesystem::file_size(autosave, ec);
    if (!ec)
        *file = read_file(autosave, MAX_SAVE);
    if (!*file || (*file)->size() != size)
        return Status::failed("the player's autosave does not read, so no copy of it was made");
    return Status::good();
}

Status AutosaveCopy::keep_old(const std::string &career) const
{
    bool changed = false;
    if (Status st = put_back(true, &changed); !st.ok())
        return st;
    std::optional<std::string> own;
    std::filesystem::file_time_type time{};
    if (Status st = read(&own, &time); !st.ok())
        return st;
    auto id = own ? read_save_id(*own) : std::nullopt;
    if (!own || (id && id->career == career))
        return Status::good();
    std::string name = OLD_PREFIX + (id && valid_career_id(id->career) ? id->career : std::string("unknown")) + ".sav";
    std::error_code ec;
    auto to = dir_ / name;
    if (auto at = std::filesystem::last_write_time(to, ec); !ec && at >= time)
        return Status::good();
    if (Status st = write_whole(to, *own, &time); !st.ok())
        return Status::failed("the player's autosave of another career was not copied: " + st.reason);
    std::vector<std::pair<std::filesystem::file_time_type, std::filesystem::path>> old;
    for (std::filesystem::directory_iterator it(dir_, ec), end; !ec && it != end; it.increment(ec)) {
        std::string file = utf8(it->path().filename());
        if (file.rfind(OLD_PREFIX, 0) != 0 || !file.ends_with(".sav") || file == name)
            continue;
        std::error_code time_ec;
        auto at = std::filesystem::last_write_time(it->path(), time_ec);
        if (!time_ec)
            old.emplace_back(at, it->path());
    }
    std::sort(old.begin(), old.end());
    for (size_t i = 0; i + MAX_OLD <= old.size(); i++)
        std::filesystem::remove(old[i].second, ec);
    return Status::good();
}

Status AutosaveCopy::take(const std::string &received) const
{
    auto id = read_save_id(received);
    if (!id)
        return Status::failed("the received career's save file does not name its career");
    bool changed = false;
    if (Status st = put_back(true, &changed); !st.ok())
        return st;
    std::optional<std::string> own;
    std::filesystem::file_time_type time{};
    if (Status st = read(&own, &time); !st.ok())
        return st;
    if (own)
        if (Status st = write_whole(dir_ / COPY_FILE, *own, &time); !st.ok())
            return Status::failed("the player's autosave was not copied: " + st.reason);
    // Written last: a copy without it is from a load that never started.
    Status st =
        write_whole(dir_ / ROOM_FILE, id->career + " " + std::to_string(id->day) + (own ? " kept\n" : " none\n"), nullptr);
    return st.ok() ? st : Status::failed("the note beside the player's autosave copy was not written: " + st.reason);
}

Status AutosaveCopy::put_back(bool over, bool *changed) const
{
    *changed = false;
    std::error_code ec;
    auto autosave = saves_ / AUTOSAVE_FILE, copy = dir_ / COPY_FILE, note = dir_ / ROOM_FILE;
    auto drop = [&](const std::filesystem::path &file) {
        std::filesystem::remove(file, ec);
        return ec ? Status::failed(file.filename().string() + " was not removed: " + ec.message()) : Status::good();
    };
    bool noted = std::filesystem::exists(note, ec);
    if (ec)
        return Status::failed("the note beside the player's autosave copy does not read: " + ec.message());
    if (!noted)
        return drop(copy);
    auto room = read_room(note);
    bool kept = std::filesystem::exists(copy, ec);
    bool there = !ec && std::filesystem::exists(autosave, ec);
    if (ec)
        return Status::failed("the player's autosave does not read: " + ec.message());
    if (room && room->kept && !kept)
        return over ? drop(note) : Status::good();
    std::optional<std::string> own, now;
    if ((kept && !(own = read_file(copy, MAX_SAVE))) || (there && !(now = read_file(autosave, MAX_SAVE))))
        return Status::failed("the player's autosave or its copy does not read");
    auto now_id = now ? read_save_id(*now) : std::nullopt, own_id = own ? read_save_id(*own) : std::nullopt;
    bool other_career = room && own_id && own_id->career != room->id.career;
    bool rooms = now_id && (!room || (now_id->career == room->id.career && (other_career || now_id->day == room->id.day)));
    bool newer = now_id && !rooms;
    if (newer && kept) {
        auto at = std::filesystem::last_write_time(autosave, ec);
        newer = !ec && at > std::filesystem::last_write_time(copy, ec) && !ec;
    }
    if (!newer && kept) {
        auto time = std::filesystem::last_write_time(copy, ec);
        Status st = ec ? Status::failed(ec.message()) : write_whole(autosave, *own, &time);
        if (st.ok() && read_file(autosave, MAX_SAVE) != own)
            st = Status::failed("it does not read back as it was written");
        if (!st.ok())
            return Status::failed("the player's autosave did not go back: " + st.reason + "; it is kept in " + COPY_FILE);
        *changed = now != own;
    } else if (!newer && there) {
        std::filesystem::rename(autosave, dir_ / RECEIVED_FILE, ec);
        if (ec)
            return Status::failed("the received career did not move out of the autosave: " + ec.message());
        *changed = true;
    }
    if (!over)
        return Status::good();
    if (Status st = drop(copy); !st.ok())
        return st;
    return drop(note);
}

namespace {

constexpr std::string_view BACKUP_MARK = "-before-addon-";
constexpr size_t STAMP = 15;

// Seconds since 1970 as the launcher names its own backups by, in UTC: 20261227-104530.
std::string stamp(int64_t secs)
{
    using namespace std::chrono;
    const sys_seconds at{seconds{secs}};
    const auto day = floor<days>(at);
    const year_month_day date{day};
    const hh_mm_ss time{at - day};
    char text[32];
    std::snprintf(text, sizeof text, "%04d%02u%02u-%02d%02d%02d", static_cast<int>(date.year()),
                  static_cast<unsigned>(date.month()), static_cast<unsigned>(date.day()), static_cast<int>(time.hours().count()),
                  static_cast<int>(time.minutes().count()), static_cast<int>(time.seconds().count()));
    return text;
}

// Whether `name` is one CareerBackups gives a copy of `kind`.
bool backup_of(std::string_view name, std::string_view kind)
{
    if (name.size() < STAMP || name[8] != '-' || !name.ends_with(".sav"))
        return false;
    for (size_t i = 0; i < STAMP; i++)
        if (i != 8 && (name[i] < '0' || name[i] > '9'))
            return false;
    return name.substr(STAMP).starts_with(std::string(BACKUP_MARK) + std::string(kind) + "-");
}

uint64_t free_space(const std::filesystem::path &dir)
{
    std::error_code ec;
    const auto space = std::filesystem::space(dir, ec);
    return ec ? UINT64_MAX : space.available;
}

} // namespace

void CareerBackups::set(std::filesystem::path dir, std::function<uint64_t(const std::filesystem::path &)> space)
{
    dir_ = std::move(dir);
    space_ = space ? std::move(space) : free_space;
    first_.clear();
    careers_.clear();
    autosave_.reset();
}

Status CareerBackups::keep(const std::string &file, const std::string &career, const std::string &addon, int64_t now,
                           std::string *name)
{
    if (dir_.empty())
        return Status::unavailable("the launcher named no folder for backups");
    std::error_code ec;
    std::filesystem::create_directories(dir_, ec);
    if (space_(dir_) < file.size() + SPARE)
        return Status::failed("there is not enough free space on the disk");
    const char *kind = first_.empty() ? FIRST : careers_.count(career) ? AGAIN : CAREER;
    std::string by = addon.substr(0, 64);
    for (char &c : by)
        if (!((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '.' || c == '-' || c == '_'))
            c = '_';
    do
        *name = stamp(now++) + std::string(BACKUP_MARK) + kind + "-" + by + ".sav";
    while (std::filesystem::exists(dir_ / *name, ec));
    if (Status st = write_whole(dir_ / *name, file, nullptr); !st.ok())
        return st;
    if (first_.empty())
        first_ = *name;
    careers_.insert(career);
    prune(*name);
    return Status::good();
}

void CareerBackups::prune(const std::string &written) const
{
    std::vector<std::string> firsts, careers, agains;
    std::error_code ec;
    for (std::filesystem::directory_iterator it(dir_, ec), end; !ec && it != end; it.increment(ec)) {
        std::string name = utf8(it->path().filename());
        if (backup_of(name, FIRST))
            firsts.push_back(std::move(name));
        else if (backup_of(name, CAREER))
            careers.push_back(std::move(name));
        else if (backup_of(name, AGAIN))
            agains.push_back(std::move(name));
    }
    auto drop = [&](std::vector<std::string> &names, size_t most) {
        std::sort(names.begin(), names.end());
        for (size_t i = 0; i + most < names.size(); i++)
            if (names[i] != written && names[i] != first_)
                std::filesystem::remove(dir_ / names[i], ec);
    };
    drop(firsts, STARTS);
    drop(careers, CAREERS);
    drop(agains, AGAINS);
}

void remove_slot(const std::filesystem::path &saves, const std::string &slot)
{
    std::error_code ec;
    std::filesystem::remove(saves / (slot + ".sav"), ec);
}

Status write_slot(const std::filesystem::path &saves, const std::string &slot, const std::string &file)
{
    Status st = write_whole(saves / (slot + ".sav"), file, nullptr);
    return st.ok() ? st : Status::failed("the save was not written: " + st.reason);
}

namespace {

// An FString in the game's own memory (FMemory::Malloc), so the game may free it: {data, num, max}, num counting the
// terminating 0.
bool game_fstring(Platform &p, const SlotSites &s, const std::string &text, uint8_t out[career::FSTRING_SIZE])
{
    ByteArray str{};
    if (!game_string(p, s.malloc, s.free, widen(text), &str))
        return false;
    std::memcpy(out, &str, career::FSTRING_SIZE);
    return true;
}

} // namespace

std::string slot_for(std::string_view name)
{
    if (name.empty() || name.size() > career::MAX_SLOT_NAME)
        return {};
    for (char c : name)
        if (!((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_' || c == '-'))
            return {};
    return career::SLOT_PREFIX + std::string(name);
}

std::string slot_for(std::string_view name, const std::string &addon)
{
    if (name.starts_with(career::ROOM_SLOTS) || slot_for(name).empty())
        return {};
    // An id has dots, which a slot can't; the number keeps two ids apart that differ only there.
    std::string by;
    uint32_t hash = 2166136261u;
    for (char c : addon.substr(0, 64)) {
        hash = (hash ^ static_cast<uint8_t>(c)) * 16777619u;
        by += (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-' ? c : '_';
    }
    char number[9];
    std::snprintf(number, sizeof number, "%08x", static_cast<unsigned>(hash));
    return career::SLOT_PREFIX + by + "-" + number + "-" + std::string(name);
}

Saving saving(Platform &p, uintptr_t handler)
{
    uint8_t state = 0, on = 0;
    int32_t asked = 0;
    if (!handler || !p.get(handler + career::HANDLER_SAVE_STATE, &state))
        return Saving::no;
    if (state != 0)
        return Saving::busy;
    bool waits = p.get(handler + career::HANDLER_AUTOSAVE, &on) && on &&
                 p.get(handler + career::HANDLER_AUTOSAVE_REQUESTS, &asked) && asked > 0;
    return waits ? Saving::asked : Saving::no;
}

Status start_save(Platform &p, const SlotSites &s, uintptr_t handler, const std::string &slot)
{
    uint8_t state = 0;
    if (!handler || !p.get(handler + career::HANDLER_SAVE_STATE, &state))
        return Status::refused("no career is loaded (the save handler does not read)");
    if (state != 0)
        return Status::busy("the game is saving");
    uint8_t name[career::OPTIONAL_STRING_SIZE] = {};
    uint8_t delegate[career::DELEGATE_SIZE] = {};
    if (!game_fstring(p, s, slot, name))
        return Status::failed("the game's FMemory::Malloc did not give the slot name memory");
    name[career::OPTIONAL_SET] = 1;
    uintptr_t ret = 0;
    if (!p.call4(s.save, handler, reinterpret_cast<uintptr_t>(name), career::SAVE_KIND_CAREER,
                 reinterpret_cast<uintptr_t>(delegate), &ret))
        return Status::failed("SaveGameHandler_SaveSlot faulted");
    if (!p.get(handler + career::HANDLER_SAVE_STATE, &state) || state == 0)
        return Status::refused("the game did not start the save");
    return Status::good();
}

Status start_load(Platform &p, const SlotSites &s, uintptr_t world, const std::string &slot)
{
    if (!world)
        return Status::refused("the game has no world to load into");
    std::vector<uint8_t> params(career::START_PARAMS_SIZE, 0);
    uint8_t name[career::FSTRING_SIZE] = {};
    if (!game_fstring(p, s, slot, name))
        return Status::failed("the game's FMemory::Malloc did not give the slot name memory");
    uintptr_t at = reinterpret_cast<uintptr_t>(params.data()), ret = 0;
    bool ok =
        p.call4(s.load_params, at, reinterpret_cast<uintptr_t>(name), 0, 0, &ret) && p.call(s.start_game, world, at, 0, &ret);
    uintptr_t data = 0;
    std::memcpy(&data, name, 8);
    p.call(s.free, data, 0, 0, &ret);
    for (uintptr_t off : career::START_PARAMS_STRINGS) {
        std::memcpy(&data, params.data() + off, 8);
        if (data)
            p.call(s.free, data, 0, 0, &ret);
    }
    return ok ? Status::good() : Status::failed("GameStartParams_InitLoad or GameFlow_StartGame faulted");
}

} // namespace f1m
