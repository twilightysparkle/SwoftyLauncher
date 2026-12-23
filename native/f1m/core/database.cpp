#include "database.hpp"

#include <algorithm>
#include <cstdint>
#include <functional>
#include <map>
#include <optional>
#include <vector>

namespace f1m {

namespace {

constexpr std::string_view MAGIC("SQLite format 3\0", 16);
constexpr size_t HEADER = 100, NAMED = 6;
constexpr uint8_t INDEX_INNER = 2, TABLE_INNER = 5, INDEX_LEAF = 10, TABLE_LEAF = 13;

// Every read is checked against its page; a bad one makes the whole image unreadable.
class Reader {
public:
    using Row = std::function<void(int64_t, std::string_view)>;

    static std::optional<Reader> open(std::string_view image)
    {
        if (image.size() < HEADER || image.substr(0, MAGIC.size()) != MAGIC)
            return std::nullopt;
        Reader r;
        r.image_ = image;
        r.page_ = be(image, 16, 2) == 1 ? 65536 : be(image, 16, 2);
        uint32_t reserved = static_cast<uint8_t>(image[20]);
        if (r.page_ < 512 || (r.page_ & (r.page_ - 1)) || reserved > r.page_ - 480 || image.size() % r.page_)
            return std::nullopt;
        r.usable_ = r.page_ - reserved;
        return r;
    }

    bool rows(uint32_t root, const Row &row)
    {
        visited_ = 0;
        return walk(root, 0, row);
    }

    uint32_t encoding() const { return be(image_, 56, 4); }

    static uint32_t be(std::string_view s, size_t at, size_t n)
    {
        uint32_t v = 0;
        for (size_t i = 0; i < n; i++)
            v = v << 8 | static_cast<uint8_t>(s[at + i]);
        return v;
    }

    static bool varint(std::string_view s, size_t *at, uint64_t *v)
    {
        *v = 0;
        for (int i = 0; i < 9; i++) {
            if (*at >= s.size())
                return false;
            auto byte = static_cast<uint8_t>(s[(*at)++]);
            if (i == 8) {
                *v = *v << 8 | byte;
                return true;
            }
            *v = *v << 7 | (byte & 0x7f);
            if (!(byte & 0x80))
                return true;
        }
        return true;
    }

private:
    std::string_view page(uint32_t n) const
    {
        if (!n || n > image_.size() / page_)
            return {};
        return image_.substr(size_t{n - 1} * page_, usable_);
    }

    bool payload(std::string_view p, size_t at, uint64_t size, bool table, std::string *out) const
    {
        if (size > image_.size())
            return false;
        const uint64_t most = table ? usable_ - 35 : (usable_ - 12) * 64 / 255 - 23, least = (usable_ - 12) * 32 / 255 - 23;
        uint64_t local = size;
        if (size > most) {
            local = least + (size - least) % (usable_ - 4);
            if (local > most)
                local = least;
        }
        const bool more = local < size;
        if (at > p.size() || p.size() - at < local + (more ? 4 : 0))
            return false;
        out->assign(p.substr(at, local));
        uint32_t next = more ? be(p, at + local, 4) : 0;
        while (out->size() < size) {
            std::string_view o = page(next);
            if (o.empty())
                return false;
            out->append(o.substr(4, std::min<uint64_t>(size - out->size(), usable_ - 4)));
            next = be(o, 0, 4);
        }
        return true;
    }

    bool walk(uint32_t n, int depth, const Row &row)
    {
        std::string_view p = page(n);
        if (p.empty() || depth > 40 || ++visited_ > image_.size() / page_)
            return false;
        const size_t head = n == 1 ? HEADER : 0;
        const auto type = static_cast<uint8_t>(p[head]);
        const bool table = type == TABLE_INNER || type == TABLE_LEAF, inner = type == TABLE_INNER || type == INDEX_INNER;
        if (!table && type != INDEX_INNER && type != INDEX_LEAF)
            return false;
        const size_t cells = head + (inner ? 12 : 8), count = be(p, head + 3, 2);
        if (cells + count * 2 > p.size())
            return false;
        std::string body;
        for (size_t i = 0; i < count; i++) {
            size_t at = be(p, cells + i * 2, 2);
            if (inner) {
                if (at + 4 > p.size() || !walk(be(p, at, 4), depth + 1, row))
                    return false;
                at += 4;
            }
            if (type == TABLE_INNER)
                continue;
            uint64_t size = 0, id = 0;
            if (!varint(p, &at, &size) || (table && !varint(p, &at, &id)) || !payload(p, at, size, table, &body))
                return false;
            row(static_cast<int64_t>(id), body);
        }
        return !inner || walk(be(p, head + 8, 4), depth + 1, row);
    }

    std::string_view image_;
    uint32_t page_ = 0, usable_ = 0;
    size_t visited_ = 0;
};

struct Entry {
    std::string sql;
    uint32_t root = 0;
};

// The columns of a stored row as text or whole numbers; blobs and reals stay empty, which a schema row has none of.
bool columns(std::string_view row, std::vector<std::string> *text, std::vector<int64_t> *number)
{
    size_t at = 0;
    uint64_t head = 0;
    if (!Reader::varint(row, &at, &head) || head > row.size())
        return false;
    size_t body = head;
    while (at < head) {
        uint64_t type = 0;
        if (!Reader::varint(row, &at, &type))
            return false;
        static constexpr size_t SIZES[] = {0, 1, 2, 3, 4, 6, 8, 8, 0, 0, 0, 0};
        const uint64_t size = type < 12 ? SIZES[type] : (type - 12) / 2;
        if (size > row.size() - body)
            return false;
        int64_t v = type == 9;
        if (type >= 1 && type <= 6) {
            v = static_cast<int8_t>(row[body]);
            for (size_t i = 1; i < size; i++)
                v = static_cast<int64_t>(static_cast<uint64_t>(v) << 8 | static_cast<uint8_t>(row[body + i]));
        }
        number->push_back(v);
        text->emplace_back(type >= 13 && type % 2 ? row.substr(body, size) : std::string_view{});
        body += size;
    }
    return true;
}

bool schema(Reader &r, std::map<std::string, Entry> *tables)
{
    bool good = true;
    bool read = r.rows(1, [&](int64_t, std::string_view row) {
        std::vector<std::string> text;
        std::vector<int64_t> number;
        if (!columns(row, &text, &number) || text.size() != 5) {
            good = false;
            return;
        }
        // An index says nothing its table does not.
        if (text[0] == "index")
            return;
        const auto root = number[3];
        if (root < 0 || root > UINT32_MAX ||
            !tables->emplace(text[0] + " " + text[1], Entry{text[4], static_cast<uint32_t>(root)}).second)
            good = false;
    });
    return read && good;
}

bool contents(Reader &r, uint32_t root, std::string *out)
{
    out->clear();
    return r.rows(root, [&](int64_t id, std::string_view row) {
        const uint64_t size = row.size();
        out->append(reinterpret_cast<const char *>(&id), sizeof id);
        out->append(reinterpret_cast<const char *>(&size), sizeof size);
        out->append(row);
    });
}

} // namespace

TablesDiffer compare_tables(std::string_view a, std::string_view b)
{
    auto ra = Reader::open(a), rb = Reader::open(b);
    std::map<std::string, Entry> ta, tb;
    if (!ra || !rb)
        return {false, std::string(ra ? "the received" : "the running") + " career does not read as a database", false, {}};
    if (a == b)
        return {true, {}, true, {}};
    if (!schema(*ra, &ta) || !schema(*rb, &tb))
        return {false, "a career's list of tables does not read", false, {}};
    if (ra->encoding() != rb->encoding())
        return {false, "the text encodings differ", false, {}};
    std::vector<std::string> differ;
    std::string x, y;
    for (const auto &[name, entry] : ta) {
        auto other = tb.find(name);
        if (other == tb.end() || other->second.sql != entry.sql) {
            differ.push_back(name);
            continue;
        }
        if (!entry.root && !other->second.root)
            continue;
        if (!contents(*ra, entry.root, &x) || !contents(*rb, other->second.root, &y))
            return {false, name + " does not read", false, {}};
        if (x != y)
            differ.push_back(name);
    }
    for (const auto &[name, entry] : tb)
        if (!ta.contains(name))
            differ.push_back(name);
    if (differ.empty())
        return {true, {}, true, {}};
    static constexpr std::string_view TABLE = "table ";
    std::vector<std::string> tables;
    for (const auto &name : differ)
        if (name.starts_with(TABLE))
            tables.push_back(name.substr(TABLE.size()));
    std::string why = std::to_string(differ.size()) + " differ: ";
    for (size_t i = 0; i < differ.size() && i < NAMED; i++)
        why += (i ? ", " : "") + differ[i];
    return {false, why + (differ.size() > NAMED ? ", ..." : ""), true, std::move(tables)};
}

} // namespace f1m
