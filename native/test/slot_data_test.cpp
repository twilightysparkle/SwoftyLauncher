#include "core/career/slot_data_unpack.hpp"
#include "core/career/slot_weekends_logic.hpp"

#include <cstdio>
#include <string>
#include <vector>

namespace sw = career::slot_weekends;
namespace sd = career::slot_data;
using Bytes = std::vector<uint8_t>;

static int failures;

static void expect(bool ok, const char *what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    failures += !ok;
}

static void put(Bytes &b, uint64_t v, int n)
{
    for (int i = 0; i < n; i++)
        b.push_back(uint8_t(v >> (8 * i)));
}

static void key(Bytes &b, const char *name, const char (&type)[5])
{
    const std::string text = name;
    b.push_back(uint8_t(text.size()));
    b.insert(b.end(), text.begin(), text.end());
    put(b, career::bag_scan::fourcc(type), 4);
}

// A career bag with one race weekend of the live row (stat 7, label "gp").
static Bytes career_bag()
{
    Bytes b;
    put(b, 1, 8);
    put(b, 2, 8);
    key(b, "stat", "ui16");
    put(b, 7, 2);
    key(b, "number", "ui32");
    put(b, career::calendar_hash::name_hash("gp"), 4);
    return b;
}

// As the game writes it: a streaming compression, so the frame carries no content size.
static Bytes packed(const Bytes &plain)
{
    std::unique_ptr<ZSTD_CStream, size_t (*)(ZSTD_CStream *)> stream(ZSTD_createCStream(), ZSTD_freeCStream);
    Bytes out(ZSTD_compressBound(plain.size()) + 64);
    ZSTD_inBuffer in{plain.data(), plain.size(), 0};
    ZSTD_outBuffer to{out.data(), out.size(), 0};
    ZSTD_compressStream2(stream.get(), &to, &in, ZSTD_e_continue);
    ZSTD_compressStream2(stream.get(), &to, &in, ZSTD_e_end);
    out.resize(to.pos);
    return out;
}

int main()
{
    const sw::Keys keys = sw::keys_of({{7, {"gp"}}});
    const Bytes plain = career_bag(), frame = packed(plain);
    Bytes with_header(16, 0);
    with_header.insert(with_header.end(), frame.begin(), frame.end());
    Bytes out;

    expect(ZSTD_getFrameContentSize(frame.data(), frame.size()) == ZSTD_CONTENTSIZE_UNKNOWN, "the frame has no content size");
    expect(sw::count(frame.data(), frame.size(), keys) == std::nullopt, "the packed bytes are not a bag");
    expect(sw::count(frame.data(), frame.size(), keys, sd::unpack) == 1u, "a packed career's weekends are counted");
    expect(sw::count(with_header.data(), with_header.size(), keys, sd::unpack) == 1u, "also behind a stream header");
    expect(sw::count(plain.data(), plain.size(), keys, sd::unpack) == 1u, "and a plain bag still is");
    expect(!sd::unpack(frame.data(), frame.size() - 1, out), "a cut frame does not unpack");
    expect(!sd::unpack(plain.data(), plain.size(), out), "nor do bytes with no frame");

    sw::Counts counts;
    expect(counts.of("a", frame.data(), frame.size(), keys, sd::unpack) == 1u &&
               counts.of("a", frame.data(), frame.size(), keys, sd::unpack) == 1u && counts.walked == 1,
           "unchanged bytes are unpacked once");

    sw::Tracker tracker;
    const auto lines = tracker.note({{"a", "slot a", std::nullopt, sw::head(frame.data(), frame.size())}}, true);
    expect(lines.size() == 1 && lines[0].find("did not read at profile load (") != std::string::npos &&
               lines[0].find("start 28b52ffd") != std::string::npos,
           "a career that does not read says what its data starts with");
    return failures ? 1 : 0;
}
