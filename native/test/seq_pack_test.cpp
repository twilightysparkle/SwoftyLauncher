#include "core/hud/overlay/seq_pack.hpp"

#include <cstdio>
#include <cstring>
#include <fstream>
#include <initializer_list>
#include <iterator>
#include <string>
#include <utility>
#include <vector>

using namespace hud::seq;

namespace {

using Bytes = std::vector<uint8_t>;

int checks = 0;
int failures = 0;

void fail(const std::string &name, const std::string &why)
{
    ++failures;
    std::printf("FAIL: %s: %s\n", name.c_str(), why.c_str());
}

void expect_pack(PackError got, PackError want, const std::string &name)
{
    ++checks;
    if (got != want) {
        fail(name, std::string("got ") + describe(got) + ", want " + describe(want));
    }
}

void expect_frame(FrameError got, FrameError want, const std::string &name)
{
    ++checks;
    if (got != want) {
        fail(name, std::string("got ") + describe(got) + ", want " + describe(want));
    }
}

void expect_true(bool cond, const std::string &name)
{
    ++checks;
    if (!cond) {
        fail(name, "condition false");
    }
}

void put32(Bytes &b, size_t at, uint32_t v)
{
    for (size_t i = 0; i < 4; ++i) {
        b[at + i] = uint8_t(v >> (8 * i));
    }
}

void put64(Bytes &b, size_t at, uint64_t v)
{
    for (size_t i = 0; i < 8; ++i) {
        b[at + i] = uint8_t(v >> (8 * i));
    }
}

Bytes header_of(uint32_t count, uint64_t file_size)
{
    Bytes b(HEADER_SIZE, 0);
    std::memcpy(b.data(), MAGIC.data(), MAGIC.size());
    put32(b, 8, 64);
    put32(b, 12, 1920);
    put32(b, 16, 1080);
    put32(b, 20, 50);
    put32(b, 24, 1);
    put32(b, 28, count);
    put64(b, 40, 64);
    put64(b, 48, 64 + 16ull * count);
    put64(b, 56, file_size);
    return b;
}

Header valid_header(uint32_t count, uint64_t file_size)
{
    Bytes b = header_of(count, file_size);
    Header h{};
    const PackError e = read_header(b.data(), b.size(), file_size, h);
    if (e != PackError::ok) {
        fail("helper valid_header", describe(e));
    }
    return h;
}

struct Entry {
    uint64_t offset;
    uint32_t size, crc;
};

Bytes index_bytes(const std::vector<Entry> &es)
{
    Bytes b;
    for (const Entry &e : es) {
        Bytes row(16, 0);
        put64(row, 0, e.offset);
        put32(row, 8, e.size);
        put32(row, 12, e.crc);
        b.insert(b.end(), row.begin(), row.end());
    }
    return b;
}

void add(Bytes &b, std::initializer_list<uint8_t> bytes) { b.insert(b.end(), bytes); }

Bytes make_jpeg(uint32_t w, uint32_t h, uint8_t precision = 8, uint8_t comps = 3, uint8_t sof = 0xC0)
{
    Bytes j;
    add(j, {0xFF, 0xD8});
    add(j, {0xFF, 0xE0, 0x00, 0x10, 'J', 'F', 'I', 'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0});
    add(j, {0xFF, sof, 0x00, 0x11, precision, uint8_t(h >> 8), uint8_t(h), uint8_t(w >> 8), uint8_t(w), comps});
    for (uint8_t c = 1; c <= comps; ++c) {
        add(j, {c, 0x11, 0});
    }
    add(j, {0xFF, 0xDA, 0x00, 0x0C, 0x03, 0x01, 0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3F, 0x00});
    for (int i = 0; i < 300; ++i) {
        j.push_back(uint8_t(0x12 + i));
    }
    add(j, {0xFF, 0xD9});
    return j;
}

Bytes make_pack(const std::vector<Bytes> &frames)
{
    const uint32_t count = uint32_t(frames.size());
    uint64_t total = 64 + 16ull * count;
    for (const Bytes &f : frames) {
        total += f.size();
    }
    Bytes out = header_of(count, total);
    uint64_t offset = 64 + 16ull * count;
    for (const Bytes &f : frames) {
        Bytes row(16, 0);
        put64(row, 0, offset);
        put32(row, 8, uint32_t(f.size()));
        put32(row, 12, crc32(f.data(), f.size()));
        out.insert(out.end(), row.begin(), row.end());
        offset += f.size();
    }
    for (const Bytes &f : frames) {
        out.insert(out.end(), f.begin(), f.end());
    }
    return out;
}

PackError open_pack(const Bytes &b, uint64_t real_size, std::vector<Frame> &frames, Header &h)
{
    const PackError e = read_header(b.data(), b.size(), real_size, h);
    if (e != PackError::ok) {
        return e;
    }
    return read_index(b.data() + HEADER_SIZE, b.size() - HEADER_SIZE, h, frames);
}

FrameError check_bytes(const Bytes &data, uint32_t crc, uint32_t w, uint32_t h)
{
    return check_frame(data.data(), data.size(), crc, w, h);
}

void test_header()
{
    const Bytes good = header_of(5, 4096);
    Header h{};
    expect_pack(read_header(good.data(), good.size(), 4096, h), PackError::ok, "header valid");

    expect_pack(read_header(good.data(), 63, 4096, h), PackError::short_file, "header truncated 63");

    Bytes b = good;
    b[0] ^= 1;
    expect_pack(read_header(b.data(), b.size(), 4096, h), PackError::magic, "header bad magic");

    for (uint32_t size : {63u, 65u}) {
        b = good;
        put32(b, 8, size);
        expect_pack(read_header(b.data(), b.size(), 4096, h), PackError::header_size, "header size " + std::to_string(size));
    }

    for (uint32_t w : {0u, 1919u, 1921u, 3840u, 0xFFFFFFFFu}) {
        b = good;
        put32(b, 12, w);
        expect_pack(read_header(b.data(), b.size(), 4096, h), PackError::dimensions, "width " + std::to_string(w));
    }
    for (uint32_t ht : {1079u, 1081u, 2161u}) {
        b = good;
        put32(b, 16, ht);
        expect_pack(read_header(b.data(), b.size(), 4096, h), PackError::dimensions, "height " + std::to_string(ht));
    }

    const std::vector<std::pair<uint32_t, uint32_t>> fps_cases{{0, 0},  {121, 1}, {50, 0},  {0, 1},    {50, 1002},
                                                               {25, 1}, {60, 1},  {100, 2}, {50, 1001}};
    for (const auto &[num, den] : fps_cases) {
        b = good;
        put32(b, 20, num);
        put32(b, 24, den);
        expect_pack(read_header(b.data(), b.size(), 4096, h), PackError::fps,
                    "fps " + std::to_string(num) + "/" + std::to_string(den));
    }

    expect_pack(read_header(header_of(0, 64).data(), 64, 64, h), PackError::count, "count 0");
    expect_pack(read_header(header_of(1501, 64).data(), 64, 64, h), PackError::count, "count 1501");
    expect_pack(read_header(header_of(2001, 64).data(), 64, 64, h), PackError::count, "count 2001");

    b = good;
    put32(b, 32, 1);
    expect_pack(read_header(b.data(), b.size(), 4096, h), PackError::flags, "flags 1");
    b = good;
    put32(b, 36, 1);
    expect_pack(read_header(b.data(), b.size(), 4096, h), PackError::flags, "reserved 1");

    b = good;
    put64(b, 40, 65);
    expect_pack(read_header(b.data(), b.size(), 4096, h), PackError::layout, "index offset 65");
    b = good;
    put64(b, 48, 64 + 16 * 5 + 1);
    expect_pack(read_header(b.data(), b.size(), 4096, h), PackError::layout, "data offset +1");
    b = good;
    put64(b, 48, 0xFFFFFFFFFFFFFFF0ull);
    expect_pack(read_header(b.data(), b.size(), 4096, h), PackError::layout, "data offset huge");

    b = good;
    expect_pack(read_header(b.data(), b.size(), 4097, h), PackError::file_size, "file size field vs real");

    const uint64_t over = 600ull * 1024 * 1024 + 1;
    b = header_of(5, over);
    expect_pack(read_header(b.data(), b.size(), over, h), PackError::too_big, "file size 600 MiB + 1");
    b = header_of(5, 0xFFFFFFFFFFFFFFF0ull);
    expect_pack(read_header(b.data(), b.size(), 0xFFFFFFFFFFFFFFF0ull, h), PackError::too_big, "file size near UINT64_MAX");

    b = header_of(1500, 64);
    expect_pack(read_header(b.data(), 64, 64, h), PackError::short_file, "count 1500 header on 64-byte file");
    Header claimed{1920, 1080, 50, 1, 1500, 64, 64 + 16 * 1500, 64 + 16 * 1500 + 4 * 1500};
    std::vector<Frame> frames;
    expect_pack(read_index(b.data() + 64, 0, claimed, frames), PackError::short_file, "count 1500 index with no index bytes");
}

void test_index()
{
    const uint64_t data_off = 64 + 16 * 3;
    auto packed = [&](uint32_t size) {
        std::vector<Entry> es;
        uint64_t off = data_off;
        for (int i = 0; i < 3; ++i) {
            es.push_back({off, size, 0});
            off += size;
        }
        return es;
    };
    const uint64_t fsize = data_off + 3 * 100;
    const Header h = valid_header(3, fsize);
    std::vector<Frame> frames;

    expect_pack(read_index(index_bytes(packed(100)).data(), 48, h, frames), PackError::ok, "index valid");
    expect_true(frames.size() == 3, "index valid frame count");

    expect_pack(read_index(index_bytes(packed(3)).data(), 48, h, frames), PackError::frame_size, "frame size 3");
    expect_pack(read_index(index_bytes(packed(2 * 1024 * 1024 + 1)).data(), 48, h, frames), PackError::frame_size,
                "frame size 2 MiB + 1");
    expect_pack(read_index(index_bytes(packed(0xFFFFFFFFu)).data(), 48, h, frames), PackError::frame_size,
                "frame size 0xFFFFFFFF");

    auto mutated = [&](auto edit) {
        std::vector<Entry> es = packed(100);
        edit(es);
        return index_bytes(es);
    };

    Bytes wrap = mutated([](std::vector<Entry> &es) {
        es[0].offset = 0xFFFFFFFFFFFFFFF0ull;
        es[0].size = 32;
    });
    expect_pack(read_index(wrap.data(), 48, h, frames), PackError::frame_bounds, "offset near UINT64_MAX");
    Bytes wrap2 = mutated([](std::vector<Entry> &es) {
        es[2].offset = UINT64_MAX - 3;
        es[2].size = 8;
    });
    expect_pack(read_index(wrap2.data(), 48, h, frames), PackError::frame_bounds, "offset UINT64_MAX-3");
    Bytes below = mutated([](std::vector<Entry> &es) { es[0].offset = 0; });
    expect_pack(read_index(below.data(), 48, h, frames), PackError::frame_bounds, "offset below data");

    Bytes gap = mutated([](std::vector<Entry> &es) { es[1].offset += 1; });
    expect_pack(read_index(gap.data(), 48, h, frames), PackError::frame_order, "gap");
    Bytes overlap = mutated([](std::vector<Entry> &es) { es[1].offset -= 1; });
    expect_pack(read_index(overlap.data(), 48, h, frames), PackError::frame_order, "overlap");
    Bytes order = mutated([](std::vector<Entry> &es) { std::swap(es[0], es[1]); });
    expect_pack(read_index(order.data(), 48, h, frames), PackError::frame_order, "out of order");
    Bytes short_last = mutated([](std::vector<Entry> &es) { es[2].size = 99; });
    expect_pack(read_index(short_last.data(), 48, h, frames), PackError::frame_order, "last frame short of end");
    Bytes long_last = mutated([](std::vector<Entry> &es) { es[2].size = 101; });
    expect_pack(read_index(long_last.data(), 48, h, frames), PackError::frame_bounds, "last frame past end");

    expect_pack(read_index(index_bytes(packed(100)).data(), 47, h, frames), PackError::short_file, "index shorter than count");
}

void test_frames()
{
    const Bytes jpeg = make_jpeg(1920, 1080);
    const uint32_t good_crc = crc32(jpeg.data(), jpeg.size());
    expect_frame(check_bytes(jpeg, good_crc, 1920, 1080), FrameError::ok, "jpeg valid");
    expect_frame(check_bytes(jpeg, good_crc + 1, 1920, 1080), FrameError::crc, "crc mismatch");

    Bytes fill = jpeg;
    fill.insert(fill.begin() + 2, 0xFF);
    expect_frame(check_bytes(fill, crc32(fill.data(), fill.size()), 1920, 1080), FrameError::ok, "fill bytes before marker");

    Bytes png{0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 'I', 'H', 'D', 'R'};
    expect_frame(check_bytes(png, crc32(png.data(), png.size()), 1920, 1080), FrameError::soi, "PNG bytes");

    for (size_t len : {size_t(0), size_t(1), size_t(2)}) {
        Bytes tiny(len, 0xFF);
        expect_frame(check_bytes(tiny, crc32(tiny.data(), tiny.size()), 1920, 1080), FrameError::soi,
                     "frame of " + std::to_string(len) + " bytes");
    }

    for (size_t cut : {size_t(10), size_t(100), jpeg.size() / 2}) {
        Bytes part(jpeg.begin(), jpeg.begin() + long(cut));
        expect_true(check_bytes(part, crc32(part.data(), part.size()), 1920, 1080) != FrameError::ok,
                    "jpeg cut at " + std::to_string(cut));
    }
}

void test_frame_rules()
{
    auto run = [](const Bytes &b, uint32_t w, uint32_t h) { return check_bytes(b, crc32(b.data(), b.size()), w, h); };

    expect_frame(run(make_jpeg(1920, 1080, 8, 3, 0xC3), 1920, 1080), FrameError::sof_missing, "SOF3");
    expect_frame(run(make_jpeg(1920, 1080, 12), 1920, 1080), FrameError::precision, "12-bit precision");
    expect_frame(run(make_jpeg(1920, 1080, 8, 1), 1920, 1080), FrameError::components, "1 component");
    expect_frame(run(make_jpeg(1921, 1080), 1920, 1080), FrameError::dimensions, "wrong width");
    expect_frame(run(make_jpeg(1920, 1081), 1920, 1080), FrameError::dimensions, "wrong height");
    expect_frame(run(make_jpeg(1920, 1080, 8, 3, 0xC2), 1920, 1080), FrameError::sof_missing, "SOF2 (progressive)");
    expect_frame(run(make_jpeg(1920, 1080, 8, 3, 0xC1), 1920, 1080), FrameError::sof_missing, "SOF1 (extended)");

    Bytes overrun{0xFF, 0xD8, 0xFF, 0xE0, 0x01, 0x00};
    expect_frame(run(overrun, 1920, 1080), FrameError::walk, "segment length past n");

    Bytes walk(70000, 0);
    walk[0] = 0xFF;
    walk[1] = 0xD8;
    walk[2] = 0xFF;
    walk[3] = 0xE1;
    walk[4] = 0xFF;
    walk[5] = 0xFF;
    expect_frame(run(walk, 1920, 1080), FrameError::walk, "marker walk over 64 KiB");

    Bytes no_eoi = make_jpeg(1920, 1080);
    no_eoi[no_eoi.size() - 2] = 0;
    no_eoi[no_eoi.size() - 1] = 0;
    expect_frame(run(no_eoi, 1920, 1080), FrameError::eoi, "missing FF D9");

    Bytes sos_first{0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x0C, 0x03, 0x01, 0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3F, 0x00, 0xFF, 0xD9};
    expect_frame(run(sos_first, 1920, 1080), FrameError::sof_missing, "SOS before SOF");
}

void test_pack_from_memory()
{
    std::vector<Bytes> frames;
    for (int i = 0; i < 5; ++i) {
        frames.push_back(make_jpeg(1920, 1080));
    }
    const Bytes pack = make_pack(frames);
    std::vector<Frame> entries;
    Header h{};
    expect_pack(open_pack(pack, pack.size(), entries, h), PackError::ok, "memory pack opens");
    for (const Frame &f : entries) {
        expect_frame(check_frame(pack.data() + f.offset, f.size, f.crc, 1920, 1080), FrameError::ok, "memory pack frame");
    }
    expect_pack(open_pack(pack, pack.size() + 1, entries, h), PackError::file_size, "memory pack size mismatch");
    Bytes gap = pack;
    put64(gap, 64, 64 + 16 * 5 + 1);
    expect_pack(open_pack(gap, gap.size(), entries, h), PackError::frame_order, "memory pack first offset wrong");
}

void test_files(int argc, char **argv)
{
    for (int i = 1; i < argc; ++i) {
        const std::string path = argv[i];
        std::ifstream in(path, std::ios::binary);
        Bytes data((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());
        std::vector<Frame> entries;
        Header h{};
        expect_pack(open_pack(data, data.size(), entries, h), PackError::ok, path + " opens");
        for (size_t k = 0; k < entries.size(); ++k) {
            const Frame &f = entries[k];
            const Bytes frame(data.begin() + long(f.offset), data.begin() + long(f.offset + f.size));
            expect_frame(check_frame(frame.data(), frame.size(), f.crc, h.width, h.height), FrameError::ok,
                         path + " frame " + std::to_string(k));
            if (k == 0) {
                for (size_t cut : {size_t(10), size_t(100), frame.size() / 2}) {
                    Bytes part(frame.begin(), frame.begin() + long(cut));
                    expect_true(check_bytes(part, crc32(part.data(), part.size()), h.width, h.height) != FrameError::ok,
                                path + " real frame cut at " + std::to_string(cut));
                }
            }
        }
    }
}

void test_mutations()
{
    std::vector<Bytes> frames;
    for (int i = 0; i < 4; ++i) {
        frames.push_back(make_jpeg(1920, 1080));
    }
    const Bytes pack = make_pack(frames);
    const uint64_t real = pack.size();
    const size_t head = 64 + 16 * frames.size();
    uint64_t state = 0x9E3779B97F4A7C15ull;
    auto next = [&state]() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        return state;
    };
    int accepted = 0;
    for (int iter = 0; iter < 20000; ++iter) {
        Bytes m(pack.begin(), pack.begin() + long(head));
        const uint64_t edits = 1 + next() % 3;
        for (uint64_t e = 0; e < edits; ++e) {
            m[size_t(next() % head)] = uint8_t(next());
        }
        std::vector<Frame> entries;
        Header h{};
        if (open_pack(m, real, entries, h) != PackError::ok) {
            continue;
        }
        ++accepted;
        for (const Frame &f : entries) {
            if (f.offset > real || f.size > real - f.offset) {
                fail("mutation " + std::to_string(iter), "accepted frame outside the file");
                break;
            }
        }
    }
    std::printf("mutations: 20000, accepted by header and index: %d\n", accepted);
    checks += 20000;
}

} // namespace

int main(int argc, char **argv)
{
    test_header();
    test_index();
    test_frames();
    test_frame_rules();
    test_pack_from_memory();
    test_mutations();
    test_files(argc, argv);
    std::printf("result: %d checks, %d failures\n", checks, failures);
    return failures == 0 ? 0 : 1;
}
