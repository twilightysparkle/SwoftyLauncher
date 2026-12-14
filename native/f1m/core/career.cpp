#include "career.hpp"

#include <cstring>
#include <memory>

namespace f1m {

namespace {

// TArray<uint8>.
struct ByteArray {
    uint8_t *data;
    int32_t num, max;
};

const char SQLITE_MAGIC[16] = {'S', 'Q', 'L', 'i', 't', 'e', ' ', 'f', 'o', 'r', 'm', 'a', 't', ' ', '3', '\0'};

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
    if (!ran)
        st = Status::failed("the game's export faulted");
    else if (!out || !p.read(out, &arr, sizeof arr))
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
    p.unlock(handler + career::HANDLER_LOCK);
    return st;
}

Status import_career(Platform &p, const CareerSites &s, uintptr_t handler, const void *bytes, size_t size, std::string *note)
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

    auto data = std::make_unique<uint8_t[]>(size);
    std::memcpy(data.get(), bytes, size);
    ByteArray arr{data.get(), static_cast<int32_t>(size), static_cast<int32_t>(size)};
    ByteArray *image = &arr;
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
    p.unlock(handler + career::HANDLER_LOCK);
    if (image != &arr) {
        (void)data.release();
        *note = "the game's LoadImage kept the image it was given; it is left to the game";
    }
    return st;
}

} // namespace f1m
