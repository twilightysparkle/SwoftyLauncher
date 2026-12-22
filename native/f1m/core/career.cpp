#include "career.hpp"

#include <cstring>
#include <vector>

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

Status locked_out() { return Status::busy("the save handler is busy (a save, load or import holds its lock)"); }

} // namespace

Status export_career(Platform &p, const CareerSites &s, uintptr_t handler, std::string *bytes)
{
    uintptr_t dbm = 0;
    if (!handler || !p.get(handler + career::HANDLER_DBM, &dbm) || !dbm)
        return Status::busy("no career is loaded (the save handler has no database manager)");
    if (!p.try_lock(handler + career::HANDLER_LOCK))
        return locked_out();
    uintptr_t out = 0, ret = 0;
    bool ran = p.call(s.export_image, dbm, reinterpret_cast<uintptr_t>(&out), 0, &ret);
    ByteArray arr{};
    Status st = Status::good();
    bool owned = false;
    if (!ran)
        st = Status::failed("the game's export faulted");
    else if (!out || !(owned = p.read(out, &arr, sizeof arr)))
        st = Status::failed("the game's export gave no image");
    else if (arr.num <= 0 || !arr.data || static_cast<size_t>(arr.num) > career::MAX_IMAGE)
        st = Status::failed("the game's export gave an image of " + std::to_string(arr.num) + " bytes");
    else {
        bytes->resize(static_cast<size_t>(arr.num));
        if (!p.read(reinterpret_cast<uintptr_t>(arr.data), bytes->data(), bytes->size())) {
            bytes->clear();
            st = Status::failed("the game's export image does not read");
        }
    }
    if (owned && s.free) {
        uintptr_t freed = 0;
        if (arr.data)
            p.call(s.free, reinterpret_cast<uintptr_t>(arr.data), 0, 0, &freed);
        p.call(s.free, out, 0, 0, &freed);
    }
    p.unlock(handler + career::HANDLER_LOCK);
    return st;
}

Status import_career(Platform &p, const CareerSites &s, uintptr_t handler, const void *bytes, size_t size)
{
    if (!bytes || size < sizeof SQLITE_MAGIC || std::memcmp(bytes, SQLITE_MAGIC, sizeof SQLITE_MAGIC))
        return Status::refused("the bytes are not an SQLite database image");
    if (size > career::MAX_IMAGE)
        return Status::refused("the image is larger than " + std::to_string(career::MAX_IMAGE) + " bytes");
    uintptr_t dbm = 0;
    if (!handler || !p.get(handler + career::HANDLER_DBM, &dbm) || !dbm)
        return Status::busy("no career is loaded (the save handler has no database manager)");
    if (!p.try_lock(handler + career::HANDLER_LOCK))
        return locked_out();

    ByteArray *image = nullptr;
    if (!game_image(p, s, bytes, size, &image)) {
        p.unlock(handler + career::HANDLER_LOCK);
        return Status::failed("the game's FMemory::Malloc did not give the image memory");
    }
    uintptr_t ret = 0;
    Status st = Status::good();
    if (!p.call(s.release_cache, dbm, 0, 0, &ret)) {
        st = Status::failed("the game's ReleaseCache faulted");
    } else if (!p.call(s.load_image, dbm, reinterpret_cast<uintptr_t>(&image), 0, &ret)) {
        st = Status::failed("the game's LoadImage faulted");
    } else if (!(ret & 0xff)) {
        p.call(s.on_load_failed, dbm, 0, 0, &ret);
        p.put<uint8_t>(handler + career::HANDLER_LOADED, 0);
        st = Status::failed("the game's LoadImage refused the image; its failure step put the career back");
    }
    if (!p.call(s.rebuild_cache, dbm, 0, 0, &ret) && st.ok())
        st = Status::failed("the game's RebuildCache faulted");
    free_image(p, s, image);
    p.unlock(handler + career::HANDLER_LOCK);
    return st;
}

namespace {

// An FString in the game's own memory (FMemory::Malloc), so the game may free it: {data, num, max}, num counting the
// terminating 0.
bool game_fstring(Platform &p, const SlotSites &s, const std::string &text, uint8_t out[career::FSTRING_SIZE])
{
    std::u16string wide(text.begin(), text.end());
    wide.push_back(0);
    size_t bytes = wide.size() * sizeof(char16_t);
    uintptr_t data = 0;
    if (!p.call(s.malloc, bytes, 8, 0, &data) || !data || !p.write(data, wide.data(), bytes))
        return false;
    int32_t n = static_cast<int32_t>(wide.size());
    std::memcpy(out, &data, 8);
    std::memcpy(out + 8, &n, 4);
    std::memcpy(out + 12, &n, 4);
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
