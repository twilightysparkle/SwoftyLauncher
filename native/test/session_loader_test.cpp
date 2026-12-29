// Host-native unit test for the load-stall report's session loader section (native/src/core/diagnostics/session_loader_logic.hpp):
// the id lookup against a robin-hood node map and an MSVC-style row tree built here the way the game builds them
// (found, missing, no row, unreadable, a looping tree and a probe that never ends), the loader fields and id list the
// capture reads, the first id the update stops at, the id list verdicts and cap, the raw rows, the text of every
// branch, and what a session load waits for (session_load_logic.hpp). Built and run by native/test/run_tests.sh session_loader.

#include "core/diagnostics/session_load_logic.hpp"
#include "core/diagnostics/session_loader_logic.hpp"

#include <cstdio>
#include <cstring>
#include <map>
#include <string>
#include <vector>

namespace sl = runtime::session_loader;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

struct Mem {
    std::map<uint64_t, std::vector<uint8_t>> regions;
    uint64_t next = 0x10000000;
    size_t reads = 0;

    uint64_t alloc(size_t n)
    {
        uint64_t a = next;
        next += (n + 0x1fff) & ~uint64_t(0xfff);
        regions[a] = std::vector<uint8_t>(n);
        return a;
    }

    uint8_t *at(uint64_t a, size_t n)
    {
        auto it = regions.upper_bound(a);
        if (it == regions.begin())
            return nullptr;
        --it;
        if (a < it->first || a + n > it->first + it->second.size())
            return nullptr;
        return it->second.data() + (a - it->first);
    }

    template <class T> void put(uint64_t a, T v)
    {
        uint8_t *p = at(a, sizeof v);
        if (!p) {
            std::printf("FAIL test setup: put outside memory at 0x%llx\n", (unsigned long long)a);
            g_fail++;
            return;
        }
        std::memcpy(p, &v, sizeof v);
    }

    bool read(uint64_t a, void *out, size_t n)
    {
        reads++;
        uint8_t *p = at(a, n);
        if (!p)
            return false;
        std::memcpy(out, p, n);
        return true;
    }

    auto reader()
    {
        return [this](uint64_t a, void *out, size_t n) { return read(a, out, n); };
    }
};

struct IdMap {
    Mem &m;
    uint64_t sys = 0, owner = 0, head = 0, slots = 0, info = 0;
    uint64_t mult = 0x9e3779b97f4a7c15ull, mask = 63;
    uint32_t inc = 32;
    uint8_t shift = 0;
    size_t total = 0;
    std::vector<uint64_t> keyvals;
    std::vector<uint8_t> infos;

    IdMap(Mem &mem, uint64_t mask_, uint32_t inc_, uint8_t shift_) : m(mem), mask(mask_), inc(inc_), shift(shift_)
    {
        total = size_t(mask) + 1 + 64;
        keyvals.assign(total, 0);
        infos.assign(total + 1, 0);
        infos[total] = 1;
        sys = m.alloc(0x100);
        owner = m.alloc(0x100);
        slots = m.alloc(total * 8);
        info = m.alloc(total + 8);
        head = m.alloc(0x30);
        m.put<uint64_t>(sys + sl::kOwner, owner);
        m.put<uint64_t>(sys + sl::kMultiplier, mult);
        m.put<uint64_t>(sys + sl::kSlots, slots);
        m.put<uint64_t>(sys + sl::kInfo, info);
        m.put<uint64_t>(sys + sl::kMask, mask);
        m.put<uint32_t>(sys + sl::kInfoInc, inc);
        m.put<uint8_t>(sys + sl::kInfoShift, shift);
        m.put<uint64_t>(owner + sl::kRows, head);
        m.put<uint64_t>(head + sl::kLeft, head);
        m.put<uint64_t>(head + sl::kParent, head);
        m.put<uint64_t>(head + sl::kRight, head);
        m.put<uint8_t>(head + sl::kNil, 1);
        flush();
    }

    void home(uint32_t id, uint64_t &idx, uint32_t &want) const
    {
        uint64_t h = uint64_t(id) * mult;
        h ^= h >> 33;
        want = inc + uint32_t((h & 0x1f) >> shift);
        idx = (h >> 5) & mask;
    }

    void insert(uint32_t id, uint32_t key)
    {
        uint64_t node = m.alloc(0x10);
        m.put<uint32_t>(node + sl::kNodeId, id);
        m.put<uint32_t>(node + sl::kNodeKey, key);
        uint64_t idx;
        uint32_t want;
        home(id, idx, want);
        while (want <= infos[idx]) {
            idx++;
            want += inc;
        }
        uint64_t spot = idx, end = idx;
        while (infos[end])
            end++;
        if (want > 0xff || end >= total) {
            std::printf("FAIL test setup: the id map overflows inserting 0x%x\n", id);
            g_fail++;
            return;
        }
        for (uint64_t i = end; i > spot; i--) {
            if (infos[i - 1] + inc > 0xff) {
                std::printf("FAIL test setup: the id map overflows shifting for 0x%x\n", id);
                g_fail++;
                return;
            }
            keyvals[i] = keyvals[i - 1];
            infos[i] = uint8_t(infos[i - 1] + inc);
        }
        keyvals[spot] = node;
        infos[spot] = uint8_t(want);
        flush();
    }

    int distance(uint32_t id) const
    {
        uint64_t idx;
        uint32_t want;
        home(id, idx, want);
        for (uint64_t i = idx; i < total; i++)
            if (keyvals[i]) {
                uint32_t got = 0;
                const_cast<Mem &>(m).read(keyvals[i] + sl::kNodeId, &got, 4);
                if (got == id)
                    return int(i - idx);
            }
        return -1;
    }

    void flush()
    {
        for (size_t i = 0; i < total; i++)
            m.put<uint64_t>(slots + i * 8, keyvals[i]);
        for (size_t i = 0; i <= total; i++)
            m.put<uint8_t>(info + i, infos[i]);
    }

    void row(uint32_t key, uint32_t state)
    {
        uint64_t n = m.alloc(0x30);
        m.put<uint64_t>(n + sl::kLeft, head);
        m.put<uint64_t>(n + sl::kRight, head);
        m.put<uint8_t>(n + sl::kNil, 0);
        m.put<uint32_t>(n + sl::kRowKey, key);
        m.put<uint32_t>(n + sl::kRowState, state);
        uint64_t root = 0;
        m.read(head + sl::kParent, &root, 8);
        if (root == head) {
            m.put<uint64_t>(head + sl::kParent, n);
            m.put<uint64_t>(n + sl::kParent, head);
            return;
        }
        uint64_t x = root;
        for (;;) {
            uint32_t k = 0;
            m.read(x + sl::kRowKey, &k, 4);
            uint64_t side = key < k ? sl::kLeft : sl::kRight, child = 0;
            m.read(x + side, &child, 8);
            if (child == head) {
                m.put<uint64_t>(x + side, n);
                m.put<uint64_t>(n + sl::kParent, x);
                return;
            }
            x = child;
        }
    }
};

static uint32_t id_of(int i) { return 0x5a000000u ^ (uint32_t(i) * 2654435761u); }

static void lookups(uint64_t mask, uint32_t inc, uint8_t shift)
{
    Mem m;
    IdMap map(m, mask, inc, shift);
    std::vector<uint32_t> ids;
    uint64_t want_idx = ~uint64_t(0);
    for (int i = 100000; ids.size() < 3; i++) {
        uint64_t idx;
        uint32_t w;
        map.home(id_of(i), idx, w);
        if (want_idx == ~uint64_t(0))
            want_idx = idx;
        if (idx == want_idx)
            ids.push_back(id_of(i));
    }
    for (int i = 0; int(ids.size()) < int(mask * 4 / 10) + 3; i++)
        ids.push_back(id_of(i));
    const int n = int(ids.size());
    for (int i = 0; i < n; i++) {
        map.insert(ids[size_t(i)], 0x1000u + uint32_t(i) * 3);
        if (i % 7 != 3)
            map.row(0x1000u + uint32_t(i) * 3, uint32_t(i % 5));
    }
    int far = 0, odd = 0;
    for (int i = 0; i < n; i++) {
        int d = map.distance(ids[size_t(i)]);
        CHECK(d >= 0);
        far += d >= 2;
        odd += d % 2 == 1;
        sl::IdState e = sl::lookup(m.reader(), map.sys, ids[size_t(i)]);
        CHECK(e.id == ids[size_t(i)]);
        CHECK(e.key == 0x1000u + uint32_t(i) * 3);
        if (i % 7 == 3)
            CHECK(e.where == sl::NoRow);
        else {
            CHECK(e.where == sl::Found);
            CHECK(e.state == uint32_t(i % 5));
            CHECK(e.ready() == (i % 5 == 2));
        }
    }
    CHECK(far > 0);
    CHECK(odd > 0);
    for (int i = 50000; i < 50400; i++)
        CHECK(sl::lookup(m.reader(), map.sys, id_of(i)).where == sl::Missing);
}

static void unreadable()
{
    Mem m;
    IdMap map(m, 15, 32, 0);
    map.insert(0x1234, 7);
    map.row(7, 2);
    CHECK(sl::lookup(m.reader(), map.sys, 0x1234).where == sl::Found);
    CHECK(sl::lookup(m.reader(), 0, 0x1234).where == sl::Unread);
    CHECK(sl::lookup(m.reader(), 0x7000000000ull, 0x1234).where == sl::Unread);

    m.put<uint64_t>(map.sys + sl::kOwner, 0x7000000000ull);
    sl::IdState e = sl::lookup(m.reader(), map.sys, 0x1234);
    CHECK(e.where == sl::RowUnread);
    CHECK(e.key == 7);
    m.put<uint64_t>(map.sys + sl::kOwner, map.owner);

    m.put<uint64_t>(map.sys + sl::kSlots, 0x7000000000ull);
    CHECK(sl::lookup(m.reader(), map.sys, 0x1234).where == sl::Unread);
    m.put<uint64_t>(map.sys + sl::kSlots, map.slots);

    m.put<uint64_t>(map.sys + sl::kMask, ~uint64_t(0));
    CHECK(sl::lookup(m.reader(), map.sys, 0x1234).where == sl::Unread);
    m.put<uint64_t>(map.sys + sl::kMask, map.mask);
    CHECK(sl::lookup(m.reader(), map.sys, 0x1234).where == sl::Found);
}

static void rows()
{
    Mem m;
    IdMap map(m, 15, 32, 0);
    map.insert(0x10, 50);
    map.insert(0x20, 60);
    map.insert(0x30, 70);
    CHECK(sl::lookup(m.reader(), map.sys, 0x10).where == sl::NoRow);
    map.row(55, 2);
    map.row(40, 1);
    map.row(70, 3);
    CHECK(sl::lookup(m.reader(), map.sys, 0x10).where == sl::NoRow);
    CHECK(sl::lookup(m.reader(), map.sys, 0x20).where == sl::NoRow);
    sl::IdState e = sl::lookup(m.reader(), map.sys, 0x30);
    CHECK(e.where == sl::Found && e.state == 3);
    map.row(50, 2);
    e = sl::lookup(m.reader(), map.sys, 0x10);
    CHECK(e.where == sl::Found && e.state == 2 && e.ready());
    map.row(80, 9);
    CHECK(sl::lookup(m.reader(), map.sys, 0x20).where == sl::NoRow);

    uint64_t root = 0;
    m.read(map.head + sl::kParent, &root, 8);
    m.put<uint64_t>(root + sl::kRight, root);
    m.put<uint64_t>(root + sl::kLeft, root);
    size_t before = m.reads;
    CHECK(sl::lookup(m.reader(), map.sys, 0x30).where == sl::RowUnread);
    CHECK(m.reads - before < 1000);
}

static void endless_probe()
{
    Mem m;
    IdMap map(m, 0, 0, 0);
    uint64_t info = m.alloc(1 << 16);
    std::memset(m.at(info, 1 << 16), 0x20, 1 << 16);
    m.put<uint64_t>(map.sys + sl::kInfo, info);
    size_t before = m.reads;
    sl::IdState e = sl::lookup(m.reader(), map.sys, 0x99);
    CHECK(e.where == sl::Unread);
    CHECK(m.reads - before < 4 * size_t(sl::kProbes));
    CHECK(m.reads - before > size_t(sl::kProbes) / 2);
}

struct Loader {
    Mem m;
    IdMap map{m, 63, 32, 0};
    uint64_t at = 0, ids = 0, batch = 0;

    Loader(const std::vector<std::pair<uint32_t, int>> &list, uint32_t state = 7, uint32_t assets = 2)
    {
        at = m.alloc(sl::kRaw);
        batch = m.alloc(sl::kBatchRaw);
        ids = m.alloc(list.size() * 4 + 4);
        for (size_t i = 0; i < list.size(); i++) {
            m.put<uint32_t>(ids + i * 4, list[i].first);
            if (list[i].second >= -1)
                map.insert(list[i].first, 0x100u + uint32_t(i));
            if (list[i].second >= 0)
                map.row(0x100u + uint32_t(i), uint32_t(list[i].second));
        }
        m.put<uint32_t>(at + sl::kState, state);
        m.put<uint32_t>(at + sl::kAssets, assets);
        m.put<uint32_t>(at + sl::kSubtasks, 0);
        m.put<uint64_t>(at + sl::kIdSystem, map.sys);
        m.put<uint64_t>(at + sl::kBatch, batch);
        m.put<uint64_t>(at + sl::kIdsBegin, ids);
        m.put<uint64_t>(at + sl::kIdsEnd, ids + list.size() * 4);
        m.put<uint64_t>(at + sl::kDone, 0x143709d90ull);
        m.put<uint64_t>(at + sl::kDoneArg, 0x2000);
        m.put<uint64_t>(batch, 0xb0b0);
    }
};

static sl::Snapshot g_snap;
static char g_out[1 << 20];

static void namer(char *out, size_t cap, uint64_t at)
{
    std::snprintf(out, cap, "F1_25.exe+0x%llx", (unsigned long long)(at - 0x140000000ull));
}

static sl::Snapshot &fresh(uint64_t at, bool proven = true)
{
    g_snap.off = false;
    g_snap.why[0] = 0;
    g_snap.update = {true, at, 1000, 50};
    g_snap.unload = {true, at, 400, 1};
    g_snap.now = 3000;
    g_snap.proven = proven;
    std::snprintf(g_snap.proof, sizeof g_snap.proof, "%s", proven ? "" : "the session loader's fields are proven on X only");
    return g_snap;
}

static bool has(const char *text, const char *what) { return std::strstr(text, what) != nullptr; }

static void capture_stuck()
{
    Loader l({{0x11111111, 2}, {0x22222222, 2}, {0x33333333, 1}, {0x44444444, 2}, {0x55555555, -1}, {0x66666666, -2}});
    sl::Snapshot &s = fresh(l.at);
    sl::capture(l.m.reader(), s);
    CHECK(s.at == l.at && !s.other);
    CHECK(s.loader.read && s.loader.state == 7 && s.loader.assets == 2);
    CHECK(s.loader.batch == l.batch && s.loader.id_system == l.map.sys && s.loader.done == 0x143709d90ull);
    CHECK(s.verdict == sl::IdsOk && s.ids_total == 6 && s.ids_read == 6 && s.looked);
    CHECK(s.ids[0].ready() && s.ids[1].ready() && !s.ids[2].ready() && s.ids[3].ready());
    CHECK(s.ids[2].where == sl::Found && s.ids[2].state == 1);
    CHECK(s.ids[4].where == sl::NoRow);
    CHECK(s.ids[5].where == sl::Missing);
    sl::Counts c = sl::count(s);
    CHECK(c.ready == 3 && c.not_ready == 3 && c.unread == 0 && c.stop == 2);
    CHECK(s.raw_row[0] && s.raw_row[sl::kRaw / sl::kRow - 1]);
    CHECK(s.batch_row[0]);
    size_t n = sl::text(s, g_out, sizeof g_out, namer);
    CHECK(n == std::strlen(g_out));
    CHECK(has(g_out, "\n== Session loader ("));
    CHECK(has(g_out, "  Game_StreamingAssetLoadTask_Update: last run 2.0 s ago on 0x"));
    CHECK(has(g_out, "  Sess_Loader_UnloadSession: last run 2.6 s ago on 0x"));
    CHECK(has(g_out, "  +0x8    state 7: its tick runs Game_StreamingAssetLoadTask_Update\n"));
    CHECK(has(g_out, "  +0x10   asset load 2: the update waits until every id below reports 2\n"));
    CHECK(has(g_out, "  +0x220  completion 0x143709d90 (F1_25.exe+0x3709d90), argument (+0x228) 0x2000\n"));
    CHECK(has(g_out, ": 6 id(s); 3 report 2, 3 do not, 0 not readable\n"));
    CHECK(has(g_out, "  the update stops at id #2 0x33333333: its row's state 1\n"));
    CHECK(has(g_out, "    #0    11111111=2      #1    22222222=2      #2    33333333=1      #3    44444444=2\n"));
    CHECK(has(g_out, "    #4    55555555=no-row #5    66666666=none\n"));
    CHECK(has(g_out, "    #2 33333333: node 0x"));
    CHECK(has(g_out, "in the id map with no state row (the game's lookup answers 0)\n"));
    CHECK(!has(g_out, "    #5 66666666: node"));
    CHECK(has(g_out, "  load batch bytes at 0x"));
    CHECK(has(g_out, "    +000  000000000000b0b0 0000000000000000\n"));
    CHECK(has(g_out, "  loader bytes +0x000..+0x300 at 0x"));
    CHECK(has(g_out, "    +000  0000000000000000 0000000000000007\n"));
    CHECK(has(g_out, "    +010  0000000000000002 0000000000000000\n"));
    CHECK(has(g_out, "    +2f0  0000000000000000 0000000000000000\n"));
}

static void capture_done_and_states()
{
    Loader l({{0x1, 2}, {0x2, 2}});
    sl::Snapshot &s = fresh(l.at);
    sl::capture(l.m.reader(), s);
    sl::text(s, g_out, sizeof g_out, namer);
    CHECK(has(g_out, "  every id reports 2: the update calls the completion on its next run\n"));
    CHECK(!has(g_out, "the update stops at"));

    Loader u({{0x1, 1}}, 5, 5);
    sl::Snapshot &t = fresh(u.at);
    sl::capture(u.m.reader(), t);
    sl::text(t, g_out, sizeof g_out, namer);
    CHECK(has(g_out, "  +0x8    state 5: its tick runs Sess_Module_OnSessionUnloaded\n"));
    CHECK(has(g_out, "  +0x10   asset load 5: the update returns at once\n"));
    CHECK(!has(g_out, "the update stops at"));
    CHECK(has(g_out, "    #0    00000001=1\n"));

    u.m.put<uint64_t>(u.at + sl::kIdSystem, 0);
    u.m.put<uint64_t>(u.at + sl::kDone, 0);
    u.m.put<uint64_t>(u.at + sl::kDoneArg, 0);
    sl::capture(u.m.reader(), t);
    sl::text(t, g_out, sizeof g_out, namer);
    CHECK(has(g_out, "  +0xc0   id system 0: the update does not wait on the ids\n"));
    CHECK(has(g_out, "  +0x220  completion none (+0x220 and +0x228 are 0)\n"));
    CHECK(has(g_out, "; states not looked up\n"));
    CHECK(has(g_out, "    #0    00000001=-\n"));

    CHECK(!std::strcmp(sl::state_text(1), "its tick runs Sess_Loader_Update"));
    CHECK(!std::strcmp(sl::state_text(2), "its tick does nothing"));
    CHECK(!std::strcmp(sl::state_text(4), "its tick does nothing"));
    CHECK(!std::strcmp(sl::state_text(0), "its tick does nothing"));
    CHECK(!std::strcmp(sl::state_text(8), "its tick does nothing"));
    CHECK(!std::strcmp(sl::state_text(6), "its tick runs Sess_Loader_UpdateFrontendLoad"));
    CHECK(has(sl::state_text(3), "sub-tasks"));
    CHECK(!std::strcmp(sl::assets_text(0), "the update starts the asset load and sets 1"));
    CHECK(!std::strcmp(sl::assets_text(1), "the update returns at once"));
}

static void frontend_gate()
{
    Loader l({{0x1, 2}}, 1, 0);
    uint64_t owner = l.m.alloc(0x100), holder = l.m.alloc(0x300), object = l.m.alloc(0x100), vtable = l.m.alloc(0x200);
    const uint64_t method = 0x143709d90ull;
    l.m.put<uint64_t>(l.at + sl::kGateOwner, owner);
    l.m.put<uint64_t>(owner + sl::kGateHolder, holder);
    l.m.put<uint64_t>(holder + sl::kGateObject, object);
    l.m.put<uint64_t>(object, vtable);
    l.m.put<uint64_t>(vtable + sl::kGateSlot, method);
    l.m.put<uint64_t>(object + 0xf8, 0xfeedull);
    sl::Snapshot &s = fresh(l.at);
    sl::capture(l.m.reader(), s);
    sl::text(s, g_out, sizeof g_out, namer);
    CHECK(s.frontend.got == 5 && s.frontend.link[2] == object && s.frontend.link[4] == method);
    CHECK(has(g_out, "  +0x10   asset load 0: not started; Sess_Loader_Update does not get that far while +0x11b is 0\n"));
    CHECK(has(g_out, "  +0x11b  front-end gate 0\n"));
    CHECK(has(g_out, "    its method at vtable +0x100 0x143709d90 (F1_25.exe+0x3709d90)\n"));
    CHECK(has(g_out, "    object bytes +0x000..+0x100:\n"));
    CHECK(has(g_out, "    +0f0  0000000000000000 000000000000feed\n"));
    CHECK(!has(g_out, "is 0 or not readable"));

    const uint64_t at[5] = {l.at + sl::kGateOwner, owner + sl::kGateHolder, holder + sl::kGateObject, object,
                            vtable + sl::kGateSlot};
    const char *stops[5] = {"    [loader+0xa8] is 0 or not readable\n", "    [+0x88] is 0 or not readable\n",
                            "    [+0x260], the object is 0 or not readable\n", "    its vtable is 0 or not readable\n",
                            "    its method at vtable +0x100 is 0 or not readable\n"};
    for (int i = 4; i >= 0; i--) {
        l.m.put<uint64_t>(at[i], 0);
        sl::capture(l.m.reader(), s);
        sl::text(s, g_out, sizeof g_out, namer);
        CHECK(s.frontend.got == i);
        CHECK(has(g_out, stops[i]));
        CHECK(has(g_out, "object bytes") == (i >= 3));
    }

    l.m.put<uint8_t>(l.at + sl::kFrontendGate, 1);
    sl::capture(l.m.reader(), s);
    sl::text(s, g_out, sizeof g_out, namer);
    CHECK(has(g_out, "  +0x10   asset load 0: the update starts the asset load and sets 1\n"));
    CHECK(has(g_out, "  +0x11b  front-end gate 1\n"));
    CHECK(!has(g_out, "[loader+0xa8]"));
}

static void blind_stop()
{
    Loader l({{0x1, 2}, {0x2, 0}, {0x3, 1}});
    sl::Snapshot &s = fresh(l.at);
    sl::capture(l.m.reader(), s);
    s.ids[0].where = sl::Unread;
    sl::Counts c = sl::count(s);
    CHECK(c.unread == 1 && c.stop == -1);
    s.ids[0].where = sl::Found;
    c = sl::count(s);
    CHECK(c.stop == 1);
}

static void verdicts()
{
    Loader l({{0x1, 2}, {0x2, 2}});
    sl::Snapshot &s = fresh(l.at);
    l.m.put<uint64_t>(l.at + sl::kIdsEnd, l.ids);
    sl::capture(l.m.reader(), s);
    CHECK(s.verdict == sl::IdsEmpty && s.ids_read == 0);
    sl::text(s, g_out, sizeof g_out, namer);
    CHECK(has(g_out, ": empty: the update asks for the thumbnails again"));
    l.m.put<uint64_t>(l.at + sl::kIdsEnd, l.ids - 4);
    sl::capture(l.m.reader(), s);
    CHECK(s.verdict == sl::IdsBackwards);
    l.m.put<uint64_t>(l.at + sl::kIdsEnd, l.ids + 6);
    sl::capture(l.m.reader(), s);
    CHECK(s.verdict == sl::IdsRagged);
    l.m.put<uint64_t>(l.at + sl::kIdsEnd, l.ids + (uint64_t(4) << 21));
    sl::capture(l.m.reader(), s);
    CHECK(s.verdict == sl::IdsHuge && s.ids_read == 0);
}

static void capped()
{
    std::vector<std::pair<uint32_t, int>> list;
    for (int i = 0; i < 5000; i++)
        list.push_back({uint32_t(0x70000000 + i), -2});
    Loader l(list);
    l.m.put<uint64_t>(l.at + sl::kIdSystem, 0);
    sl::Snapshot &s = fresh(l.at);
    sl::capture(l.m.reader(), s);
    CHECK(s.ids_total == 5000 && s.ids_read == sl::kMaxIds);
    size_t n = sl::text(s, g_out, sizeof g_out, namer);
    CHECK(has(g_out, ": 5000 id(s), the first 4096 read; states not looked up\n"));
    CHECK(has(g_out, "#4095 70000fff=-"));
    CHECK(!has(g_out, "#4096"));
    CHECK(n < 200000);

    char small[64];
    size_t k = sl::text(s, small, sizeof small, namer);
    CHECK(k < sizeof small && k == std::strlen(small));
}

static void not_proven()
{
    Loader l({{0x1, 1}});
    sl::Snapshot &s = fresh(l.at, false);
    sl::capture(l.m.reader(), s);
    CHECK(!s.loader.read && s.ids_read == 0 && s.raw_row[0]);
    sl::text(s, g_out, sizeof g_out, namer);
    CHECK(has(g_out, "  fields not decoded: the session loader's fields are proven on X only\n"));
    CHECK(!has(g_out, "+0x188"));
    CHECK(!has(g_out, "load batch"));
    CHECK(has(g_out, "  loader bytes +0x000..+0x300 at 0x"));
    CHECK(has(g_out, "    +000  0000000000000000 0000000000000007\n"));
}

static void unreadable_loader()
{
    Mem m;
    uint64_t at = m.alloc(0x100);
    sl::Snapshot &s = fresh(at);
    sl::capture(m.reader(), s);
    CHECK(!s.loader.read);
    CHECK(s.raw_row[0] && s.raw_row[0xf] && !s.raw_row[0x10] && !s.raw_row[0x2f]);
    sl::text(s, g_out, sizeof g_out, namer);
    CHECK(has(g_out, "  its fields are not readable\n"));
    CHECK(has(g_out, "    +0f0  0000000000000000 0000000000000000\n"));
    CHECK(has(g_out, "    +100  not readable\n"));
}

static void probes()
{
    sl::Snapshot &s = fresh(0);
    s.update = {true, 0, 0, 0};
    s.unload = {false, 0, 0, 0};
    sl::capture([](uint64_t, void *, size_t) { return false; }, s);
    CHECK(s.at == 0);
    sl::text(s, g_out, sizeof g_out, namer);
    CHECK(has(g_out, "  Game_StreamingAssetLoadTask_Update: not run since it was hooked\n"));
    CHECK(has(g_out, "  Sess_Loader_UnloadSession: not hooked\n"));
    CHECK(has(g_out, "  no session loader seen yet\n"));

    uint64_t other = 0;
    CHECK(sl::pick({true, 0xa, 100, 1}, {true, 0xb, 200, 1}, other) == 0xb && other == 0xa);
    CHECK(sl::pick({true, 0xa, 300, 1}, {true, 0xb, 200, 1}, other) == 0xa && other == 0xb);
    CHECK(sl::pick({true, 0xa, 300, 1}, {true, 0xa, 200, 1}, other) == 0xa && other == 0);
    CHECK(sl::pick({true, 0xa, 300, 1}, {true, 0, 0, 0}, other) == 0xa && other == 0);
    CHECK(sl::pick({false, 0, 0, 0}, {true, 0xb, 5, 1}, other) == 0xb && other == 0);

    s.off = true;
    std::snprintf(s.why, sizeof s.why, "SWOFTY_SESSION_LOADER_PROBE=0");
    sl::text(s, g_out, sizeof g_out, namer);
    CHECK(has(g_out, "  off: SWOFTY_SESSION_LOADER_PROBE=0\n"));
    CHECK(!has(g_out, "Sess_Loader_UnloadSession:"));
}

struct SpawnWorld {
    Mem m;
    uint64_t at = 0, task = 0, sys = 0, slots = 0, info = 0, ids = 0, active = 0, vt = 0x1458628b0ull, other_vt = 0x145000000ull;
    uint64_t mask = 255;
    uint32_t inc = 32;
    std::vector<uint64_t> keyvals = std::vector<uint64_t>(256 + 64);
    std::vector<uint8_t> infos = std::vector<uint8_t>(256 + 65);

    SpawnWorld(const std::vector<std::pair<uint8_t, int>> &vehicles, const std::vector<uint8_t> &active_ids, bool task_at_1f0)
    {
        infos[256 + 64] = 1;
        at = m.alloc(sl::kRaw);
        task = m.alloc(0x100);
        sys = m.alloc(0x100);
        slots = m.alloc(keyvals.size() * 8);
        info = m.alloc(infos.size() + 8);
        ids = m.alloc(vehicles.size() + 8);
        active = m.alloc(active_ids.size() * sl::kActiveStride + 8);
        uint64_t mods = m.alloc(0x40), vtable = m.alloc(0x40), vtable2 = m.alloc(0x40), list_c = m.alloc(0x40);
        uint64_t other = m.alloc(0x20), mod2 = m.alloc(0x20);
        m.put<uint64_t>(vt_slot(vtable), 0x150a6b2d0ull);
        m.put<uint64_t>(task + sl::kModuleVtable, vtable);
        m.put<uint64_t>(other + sl::kModuleVtable, vtable2);
        m.put<uint64_t>(vtable2 + sl::kModuleUnloadReady, 0x14aaaaaa0ull);
        m.put<uint64_t>(mods, other);
        m.put<uint64_t>(mods + 8, task);
        m.put<uint64_t>(list_c + 8, mod2);
        m.put<uint64_t>(mod2 + sl::kModuleVtable, vtable2);
        spawn_vtable = vtable;
        m.put<uint32_t>(at + sl::kGate1c, 5);
        m.put<uint32_t>(at + sl::kGate0c, 2);
        m.put<uint64_t>(at + sl::kListABegin, mods);
        m.put<uint64_t>(at + sl::kListAEnd, mods + 16);
        m.put<uint64_t>(at + sl::kListCBegin, list_c);
        m.put<uint64_t>(at + sl::kListCEnd, list_c + 16);
        m.put<uint64_t>(at + sl::kVehicleTask, task_at_1f0 ? task : 0);
        m.put<uint64_t>(task + sl::kTaskSystem, sys);
        m.put<uint64_t>(task + sl::kTaskIdsBegin, ids);
        m.put<uint64_t>(task + sl::kTaskIdsEnd, ids + vehicles.size());
        m.put<uint64_t>(sys + sl::kSysActiveBegin, active);
        m.put<uint64_t>(sys + sl::kSysActiveEnd, active + active_ids.size() * sl::kActiveStride);
        for (size_t i = 0; i < active_ids.size(); i++)
            m.put<uint8_t>(active + i * sl::kActiveStride, active_ids[i]);
        m.put<uint64_t>(sys + sl::kSpawnMap.mult, 0x9e3779b97f4a7c15ull);
        m.put<uint64_t>(sys + sl::kSpawnMap.slots, slots);
        m.put<uint64_t>(sys + sl::kSpawnMap.info, info);
        m.put<uint64_t>(sys + sl::kSpawnMap.mask, mask);
        m.put<uint32_t>(sys + sl::kSpawnMap.inc, inc);
        m.put<uint8_t>(sys + sl::kSpawnMap.shift, 0);
        for (size_t i = 0; i < vehicles.size(); i++) {
            m.put<uint8_t>(ids + i, vehicles[i].first);
            if (vehicles[i].second == -2)
                continue;
            uint64_t node = m.alloc(0x10);
            m.put<uint32_t>(node + sl::kNodeId, vehicles[i].first);
            if (vehicles[i].second >= 0) {
                uint64_t req = m.alloc(0x6900);
                m.put<uint8_t>(req, uint8_t(vehicles[i].second));
                m.put<uint64_t>(node + sl::kNodeRequest, req);
            }
            uint64_t h = uint64_t(vehicles[i].first) * 0x9e3779b97f4a7c15ull;
            h ^= h >> 33;
            uint64_t idx = (h >> 5) & mask;
            while (infos[idx])
                idx++;
            keyvals[idx] = node;
            infos[idx] = uint8_t(inc + uint32_t(h & 0x1f));
            if (infos[idx] < inc)
                infos[idx] = uint8_t(inc);
        }
        for (size_t i = 0; i < keyvals.size(); i++)
            m.put<uint64_t>(slots + i * 8, keyvals[i]);
        for (size_t i = 0; i < infos.size(); i++)
            m.put<uint8_t>(info + i, infos[i]);
    }

    static uint64_t vt_slot(uint64_t vtable) { return vtable + sl::kModuleUnloadReady; }
    uint64_t spawn_vtable = 0;
};

static void decal_waits()
{
    SpawnWorld w({{3, 5}, {14, 4}, {18, 4}}, {}, true);
    sl::Snapshot &s = fresh(w.at);
    s.unload_proven = true;
    s.spawn_vtable = w.spawn_vtable;
    sl::capture(w.m.reader(), s);
    CHECK(s.spawning.waits == 0 && s.spawning.waits_total == 0);

    s.decals_proven = true;
    sl::capture(w.m.reader(), s);
    CHECK(s.spawning.waits == 2 && s.spawning.waits_total == 2);
    CHECK(s.spawning.wait[0].vehicle == 14 && s.spawning.wait[0].request_read && !s.spawning.wait[0].service);

    uint64_t service = w.m.alloc(0x200), list = w.m.alloc(40 * sl::kDecalStride), decal = w.m.alloc(0x40),
             empty = w.m.alloc(0x40);
    w.m.put<uint8_t>(s.spawning.wait[0].request + sl::kRequestWait, 1);
    w.m.put<uint64_t>(s.spawning.wait[0].request + sl::kRequestService, service);
    w.m.put<uint64_t>(s.spawning.wait[1].request + sl::kRequestService, 0x10);
    w.m.put<uint8_t>(service + sl::kServiceState, 2);
    w.m.put<uint8_t>(service + sl::kServicePending, 1);
    w.m.put<uint16_t>(service + sl::kServiceLivery, 812);
    w.m.put<uint64_t>(service + sl::kServiceDecalsBegin, list);
    w.m.put<uint64_t>(service + sl::kServiceDecalsEnd, list + 40 * sl::kDecalStride);
    w.m.put<uint64_t>(list, decal);
    w.m.put<uint64_t>(list + sl::kDecalStride, empty);
    w.m.put<uint16_t>(decal + sl::kDecalSet, 57);
    w.m.put<uint64_t>(decal + 0x20, 77);
    w.m.put<uint32_t>(decal + sl::kDecalArea, 3);
    w.m.put<uint16_t>(empty + sl::kDecalSet, sl::kNoDecalSet);
    sl::capture(w.m.reader(), s);
    const sl::DecalWait &d = s.spawning.wait[0];
    CHECK(d.wait == 1 && d.service_read && d.state == 2 && d.pending == 1 && d.livery == 812);
    CHECK(d.list_read && d.total == 40 && d.read == 32);
    CHECK(d.decal[0].read && d.decal[0].word[4] == 77 && d.decal[1].read && !d.decal[2].read);
    sl::text(s, g_out, sizeof g_out, namer);
    CHECK(has(g_out, "    vehicle 14 Generating, request 0x"));
    CHECK(has(g_out, ", +0x6868 1, decal service 0x"));
    CHECK(has(g_out, "      service state 2 ePreloadingDecals, regeneration pending 1, livery id 812\n"));
    CHECK(has(g_out, "      40 decal(s) in 0x"));
    CHECK(has(g_out, " set id 57, area id 3: "));
    CHECK(has(g_out, " 000000000000004d 0000000000000003\n"));
    CHECK(has(g_out, " set id none, area id 0: "));
    CHECK(has(g_out, "      decal #2 object 0x0: not readable\n"));
    CHECK(has(g_out, "      8 more decal(s) not shown\n"));
    CHECK(has(g_out, "      the service is not readable\n"));
    CHECK(has(g_out, "      its decal list is not readable\n"));
}

static void decal_waits_full_report()
{
    std::vector<std::pair<uint8_t, int>> cars;
    for (uint8_t i = 0; i < sl::kMaxDecalWaits; i++)
        cars.push_back({i, 4});
    SpawnWorld w(cars, {}, true);
    sl::Snapshot &s = fresh(w.at);
    s.unload_proven = true;
    s.spawn_vtable = w.spawn_vtable;
    s.decals_proven = true;
    sl::capture(w.m.reader(), s);
    CHECK(s.spawning.waits == sl::kMaxDecalWaits);

    uint64_t service = w.m.alloc(0x200), list = w.m.alloc(sl::kMaxDecals * sl::kDecalStride), decal = w.m.alloc(0x40);
    w.m.put<uint64_t>(service + sl::kServiceDecalsBegin, list);
    w.m.put<uint64_t>(service + sl::kServiceDecalsEnd, list + sl::kMaxDecals * sl::kDecalStride);
    for (size_t i = 0; i < sl::kMaxDecals; i++)
        w.m.put<uint64_t>(list + i * sl::kDecalStride, decal);
    for (size_t i = 0; i < s.spawning.waits; i++)
        w.m.put<uint64_t>(s.spawning.wait[i].request + sl::kRequestService, service);
    sl::capture(w.m.reader(), s);
    size_t n = sl::text(s, g_out, sizeof g_out, namer);
    CHECK(n < (size_t(128) << 10));
    CHECK(s.spawning.wait[sl::kMaxDecalWaits - 1].read == sl::kMaxDecals);
    CHECK(has(g_out, "    vehicle 7 Generating, request 0x"));
    CHECK(has(g_out, "      decal #31 object 0x"));
}

static void unload_gates_spawning()
{
    SpawnWorld w({{3, 5}, {4, 4}, {5, 3}, {9, -2}, {11, 7}, {12, -1}}, {4, 5}, true);
    sl::Snapshot &s = fresh(w.at);
    s.unload_proven = true;
    s.spawn_vtable = w.spawn_vtable;
    sl::capture(w.m.reader(), s);
    CHECK(s.unload_gates.read && s.unload_gates.gate_1c == 5 && s.unload_gates.gate_0c == 2);
    CHECK(sl::gate_where(s.unload_gates) == sl::BlockA);
    CHECK(s.list_a_total == 2 && s.list_a_read == 2 && s.list_c_total == 1 && s.list_c_read == 1);
    CHECK(!s.list_a[0].spawning && s.list_a[1].spawning && s.list_a[0].unload_ready == 0x14aaaaaa0ull);
    CHECK(s.spawning.found && s.spawning.task == w.task && s.spawning.system == w.sys);
    CHECK(s.spawning.vehicles == 6 && s.spawning.active_total == 2 && s.spawning.active_read == 2);
    const sl::Vehicle *v = s.spawning.vehicle;
    CHECK(v[0].request == sl::ReqState && v[0].state == 5 && v[0].active == sl::ActNo);
    CHECK(v[1].request == sl::ReqState && v[1].state == 4 && v[1].active == sl::ActYes);
    CHECK(v[3].request == sl::ReqNoNode && v[3].active == sl::ActNo);
    CHECK(v[4].request == sl::ReqState && v[4].state == 7);
    CHECK(v[5].request == sl::ReqNull);
    sl::text(s, g_out, sizeof g_out, namer);
    CHECK(has(g_out, "    +0x1c  block A gate 5 (A runs while 5)\n"));
    CHECK(has(g_out, "    +0xc   block C gate 2 (must be 0)\n"));
    CHECK(has(g_out, "    verdict: block A: +0x1c is 5"));
    CHECK(has(g_out, "    A #1 object 0x"));
    CHECK(has(g_out, "unload-ready (+0x30) 0x14aaaaaa0 (F1_25.exe+0xaaaaaa0)"));
    CHECK(has(g_out, "[vehicle spawning]"));
    CHECK(has(g_out, "vehicle spawning sub-task 0x"));
    CHECK(has(g_out, "(from +0x1f0)"));
    CHECK(has(g_out, "    vehicle 4   request 4 Generating, in the active list\n"));
    CHECK(has(g_out, "    vehicle 3   request 5 Ready, not in the active list\n"));
    CHECK(has(g_out, "    vehicle 9   request none (not in the request map), not in the active list\n"));
    CHECK(has(g_out, "    vehicle 11  request 7 Despawned, not in the active list\n"));
    CHECK(has(g_out, "    vehicle 12  request none (node with a null request), not in the active list\n"));
    CHECK(has(g_out, "    active list: 2 record(s) ids 4 5\n"));
    CHECK(has(g_out, "6 id(s): 4 with a live request, 3 of those not Ready, 2 in the active list;"));

    SpawnWorld none({{3, 5}}, {}, false);
    sl::Snapshot &t = fresh(none.at);
    t.unload_proven = true;
    t.spawn_vtable = none.spawn_vtable;
    sl::capture(none.m.reader(), t);
    CHECK(t.spawning.found && t.spawning.task == none.task);
    t.spawn_vtable = 0xdead;
    sl::capture(none.m.reader(), t);
    CHECK(!t.spawning.found);
    sl::text(t, g_out, sizeof g_out, namer);
    CHECK(has(g_out, "vehicle spawning sub-task: +0x1f0 is 0 and no module in either list has its vtable\n"));

    t.unload_proven = false;
    std::snprintf(t.unload_proof, sizeof t.unload_proof, "proven on X only");
    sl::capture(none.m.reader(), t);
    CHECK(!t.unload_gates.read && !t.spawning.found);
    sl::text(t, g_out, sizeof g_out, namer);
    CHECK(has(g_out, "  unload tick gates not decoded: proven on X only\n"));
}

static void gate_verdicts()
{
    sl::Unload u;
    CHECK(sl::gate_where(u) == sl::GateUnread);
    u.read = true;
    CHECK(sl::gate_where(u) == sl::BlockCTasks);
    u.gate_110 = 1;
    CHECK(sl::gate_where(u) == sl::BlockCFields);
    u.gate_24 = 2;
    CHECK(sl::gate_where(u) == sl::BlockB);
    u.gate_1c = 5;
    CHECK(sl::gate_where(u) == sl::BlockA);
    CHECK(!std::strcmp(sl::request_state_text(6), "Despawning"));
    CHECK(!std::strcmp(sl::request_state_text(99), "unknown"));
}

static void unload_unreadable()
{
    SpawnWorld w({{3, 5}}, {3}, true);
    w.m.regions.erase(w.sys);
    sl::Snapshot &s = fresh(w.at);
    s.unload_proven = true;
    s.spawn_vtable = w.spawn_vtable;
    sl::capture(w.m.reader(), s);
    CHECK(s.spawning.found && s.spawning.task_read && !s.spawning.system_read);
    CHECK(s.spawning.vehicle[0].request == sl::ReqUnread);
    sl::text(s, g_out, sizeof g_out, namer);
    CHECK(has(g_out, "the spawning system's active list is not readable"));
    CHECK(has(g_out, "request not readable"));
}

struct WorldFixture {
    Mem m;
    uint64_t at = 0, list = 0, mod = 0, vt_primary = 0x14757e8ba0ull, vt_secondary = 0x1475a8f650ull;
    uint64_t vts[2] = {};
    uint64_t base = 0x140000000ull;
    uint64_t worlds[3] = {};

    uint64_t cstr(const char *text)
    {
        uint64_t a = m.alloc(strlen(text) + 1);
        std::memcpy(m.at(a, strlen(text) + 1), text, strlen(text) + 1);
        return a;
    }

    uint64_t world(const char *name, uint32_t state, uint8_t pending)
    {
        uint64_t w = m.alloc(0x300);
        m.put<uint64_t>(w + sl::kWorldName, cstr(name));
        m.put<uint32_t>(w + sl::kWorldState, state);
        m.put<uint8_t>(w + sl::kWorldStopPending, pending);
        return w;
    }

    uint64_t vec(const std::vector<uint64_t> &items)
    {
        uint64_t holder = m.alloc(0x20), data = m.alloc(items.size() * 8 + 8);
        for (size_t i = 0; i < items.size(); i++)
            m.put<uint64_t>(data + i * 8, items[i]);
        m.put<uint64_t>(holder + sl::kVecBegin, data);
        m.put<uint64_t>(holder + sl::kVecEnd, data + items.size() * 8);
        return holder;
    }

    uint64_t task(uint64_t vtable, uint8_t busy, uint32_t kind, uint8_t stop, const char *name)
    {
        uint64_t t = m.alloc(0x100);
        m.put<uint64_t>(t + sl::kModuleVtable, vtable);
        m.put<uint8_t>(t + sl::kTaskBusy, busy);
        m.put<uint32_t>(t + sl::kTaskKind, kind);
        m.put<uint8_t>(t + sl::kTaskStopFlag, stop);
        m.put<uint64_t>(t + sl::kTaskModule, mod);
        m.put<uint64_t>(t + sl::kTaskWorldName, name ? cstr(name) : 0);
        return t;
    }

    WorldFixture(uint32_t second_state, uint8_t second_pending, const char *name2)
    {
        vts[0] = base + 0x57e8ba0;
        vts[1] = base + 0x5a8f650;
        vt_primary = vts[0];
        vt_secondary = vts[1];
        at = m.alloc(sl::kRaw);
        list = m.alloc(0x40);
        mod = m.alloc(0x100);
        uint64_t primary = world("primary_track", 0x7d2, 0);
        worlds[0] = world("secondary_a", 0x7d2, 0);
        worlds[1] = world("secondary_b", second_state, second_pending);
        m.put<uint64_t>(mod + sl::kWorldModulePrimary, primary);
        m.put<uint64_t>(mod + sl::kWorldModuleActive, vec({worlds[0], worlds[1]}));
        m.put<uint64_t>(mod + sl::kWorldModuleStopping, vec({}));
        uint64_t t0 = task(vt_primary, 1, 0, 1, nullptr), t1 = task(vt_secondary, 1, 1, 1, "Secondary_A"),
                 t2 = task(vt_secondary, 1, 1, 1, name2);
        uint64_t other_vt = m.alloc(0x40), t3 = m.alloc(0x40);
        m.put<uint64_t>(t3 + sl::kModuleVtable, other_vt);
        m.put<uint64_t>(list, t0);
        m.put<uint64_t>(list + 8, t1);
        m.put<uint64_t>(list + 16, t2);
        m.put<uint64_t>(list + 24, t3);
        m.put<uint64_t>(at + sl::kListABegin, list);
        m.put<uint64_t>(at + sl::kListAEnd, list + 32);
    }
};

static void world_tasks()
{
    WorldFixture f(0x7d6, 0, "secondary_b");
    sl::WorldSet set;
    sl::capture_worlds(f.m.reader(), f.at, f.base, f.vts, set);
    CHECK(set.read && set.total == 4 && set.got == 4);
    const sl::WorldTask &t0 = set.task[0], &t1 = set.task[1], &t2 = set.task[2], &t3 = set.task[3];
    CHECK(t0.world_task && t0.fields_read && t0.busy == 1 && t0.kind == 0 && t0.stop_flag == 1);
    CHECK(!std::strcmp(t0.name, "(null)") && t0.primary.read && !std::strcmp(t0.primary.name, "primary_track"));
    CHECK(t1.world_task && t1.kind == 1 && !std::strcmp(t1.name, "Secondary_A") && t1.active.total == 2 && t1.active.got == 2);
    CHECK(t1.active_match == 1 && sl::same_name_tasks(set, t1) == 1);
    CHECK(t1.active.world[0].state == 0x7d2 && !t1.active.world[0].stop_refused());
    CHECK(t1.active.world[1].state == 0x7d6 && t1.active.world[1].stop_refused());
    CHECK(t2.active_match == 1 && t1.stopping.read && t1.stopping.total == 0);
    CHECK(t3.read && !t3.world_task);

    sl::Snapshot &s = fresh(f.at);
    s.world_proven = true;
    s.image_base = f.base;
    s.world_vtable[0] = f.vts[0];
    s.world_vtable[1] = f.vts[1];
    sl::capture(f.m.reader(), s);
    CHECK(s.worlds.read && s.worlds.got == 4);
    sl::text(s, g_out, sizeof g_out, namer);
    CHECK(has(g_out, "world tasks in the +0x200 list"));
    CHECK(has(g_out, "#2 object 0x"));
    CHECK(has(g_out, "vtable F1_25.exe+0x5a8f650: busy +0x88 1, kind +0xc8 1 (secondary world), stop flag +0xcc 1, name +0xa0 "
                     "\"secondary_b\""));
    CHECK(has(g_out, "vtable F1_25.exe+0x57e8ba0: busy +0x88 1, kind +0xc8 0 (primary world)"));
    CHECK(has(g_out, "module +0xf0 active worlds: 2 world(s)"));
    CHECK(has(g_out, "state +0x200 0x7d6, stop pending +0x218 0, a stop request would be refused (0x25)"));
    CHECK(has(g_out, "module +0xf8 stopping worlds: 0 world(s)"));
    CHECK(has(g_out, "this name is in the +0xf0 list 1 time(s), 1 task(s) in the +0x200 list carry it"));
    CHECK(has(g_out, "vtable F1_25.exe+0x"));
    CHECK(has(g_out, "not a world task"));

    char line[640];
    sl::entering_line(set, 2, line, sizeof line);
    CHECK(has(line, "unload entering: module #2 vtable F1_25.exe+0x5a8f650 kind 1 name \"secondary_b\" busy 1, stop flag 1, "
                    "world 0x"));
    CHECK(has(line, "state 0x7d6 stop pending 0, 2 active and 0 stopping world(s)"));
    sl::entering_line(set, 0, line, sizeof line);
    CHECK(has(line, "module #0 vtable F1_25.exe+0x57e8ba0 kind 0 name \"(null)\" busy 1"));
    CHECK(has(line, "world 0x") && has(line, "state 0x7d2"));
    sl::entering_line(set, 3, line, sizeof line);
    CHECK(has(line, "module #3 vtable 0x") && has(line, "(not a world task)"));

    WorldFixture dup(0x7d2, 1, "SECONDARY_A");
    sl::capture_worlds(dup.m.reader(), dup.at, dup.base, dup.vts, set);
    CHECK(sl::same_name_tasks(set, set.task[1]) == 2 && set.task[1].active.world[1].stop_refused());
    sl::text(s, g_out, sizeof g_out, namer);

    WorldFixture none(0x7d2, 0, "nowhere");
    sl::capture_worlds(none.m.reader(), none.at, none.base, none.vts, set);
    CHECK(set.task[2].active_match == 0);
}

static void world_unreadable()
{
    WorldFixture f(0x7d2, 0, "secondary_b");
    f.m.regions.erase(f.mod);
    sl::WorldSet set;
    sl::capture_worlds(f.m.reader(), f.at, f.base, f.vts, set);
    CHECK(set.read && set.task[1].fields_read && !set.task[1].active.read && set.task[1].active_match == 0);
    sl::Snapshot &s = fresh(f.at);
    s.world_proven = true;
    s.image_base = f.base;
    s.world_vtable[0] = f.vts[0];
    s.world_vtable[1] = f.vts[1];
    sl::capture(f.m.reader(), s);
    sl::text(s, g_out, sizeof g_out, namer);
    CHECK(has(g_out, "module +0xf0 active worlds: not readable"));
    char line[640];
    sl::entering_line(set, 1, line, sizeof line);
    CHECK(has(line, "no world found") && has(line, "0 active and 0 stopping"));

    sl::capture_worlds([](uint64_t, void *, size_t) { return false; }, f.at, f.base, f.vts, set);
    CHECK(!set.read && set.got == 0);

    WorldFixture g(0x7d2, 0, "secondary_b");
    g.m.put<uint64_t>(g.at + sl::kListAEnd, g.list + 31);
    sl::capture_worlds(g.m.reader(), g.at, g.base, g.vts, set);
    CHECK(!set.read);
    g.m.put<uint64_t>(g.at + sl::kListAEnd, g.list + 32);
    uint64_t holder = 0;
    std::memcpy(&holder, g.m.at(g.mod + sl::kWorldModuleActive, 8), 8);
    g.m.put<uint64_t>(holder + sl::kVecEnd, 3);
    sl::capture_worlds(g.m.reader(), g.at, g.base, g.vts, set);
    CHECK(set.task[1].fields_read && !set.task[1].active.read);

    s.world_proven = false;
    std::snprintf(s.world_proof, sizeof s.world_proof, "proven on Steam only");
    sl::capture(f.m.reader(), s);
    sl::text(s, g_out, sizeof g_out, namer);
    CHECK(has(g_out, "  world tasks not decoded: proven on Steam only\n"));
}

static void world_loose()
{
    WorldFixture f(0x7d2, 0, "SECONDARY_A");
    uint64_t zero[2] = {};
    sl::WorldSet set;
    sl::capture_worlds(f.m.reader(), f.at, f.base, zero, set, true);
    CHECK(set.read && set.loose && set.total == 4 && set.got == 4);
    CHECK(set.task[0].world_task && set.task[0].raw_read && set.task[0].busy == 1 && set.task[0].kind == 0);
    CHECK(set.task[1].world_task && set.task[2].world_task && set.task[1].kind == 1 && set.task[2].kind == 1);
    CHECK(sl::same_name_tasks(set, set.task[1]) == 2 && sl::same_name_tasks(set, set.task[2]) == 2);
    CHECK(set.task[3].world_task && !set.task[3].raw_read);

    sl::Snapshot &s = fresh(f.at);
    s.world_proven = false;
    s.world_loose = true;
    s.image_base = f.base;
    std::snprintf(s.world_proof, sizeof s.world_proof, "layout proven on Steam only");
    sl::capture(f.m.reader(), s);
    CHECK(s.worlds.read && s.worlds.loose && s.worlds.got == 4);
    sl::text(s, g_out, sizeof g_out, namer);
    CHECK(has(g_out, "world tasks read as is (layout proven on Steam only)"));
    CHECK(has(g_out, "object bytes +0x00..+0xdf at 0x"));
    CHECK(has(g_out, "this name is in the +0xf0 list 1 time(s), 2 task(s) in the +0x200 list carry it"));
    CHECK(!has(g_out, "world tasks not decoded"));

    char line[640];
    sl::entering_line(set, 2, line, sizeof line);
    CHECK(has(line, "kind 1 name \"SECONDARY_A\" busy 1") && has(line, "[layout read as is, proven on Steam only]"));

    sl::capture_worlds(f.m.reader(), f.at, f.base, f.vts, set);
    sl::entering_line(set, 2, line, sizeof line);
    CHECK(!has(line, "read as is"));
}

static void world_names()
{
    Mem m;
    uint64_t a = m.alloc(0x20);
    char out[16];
    std::memcpy(m.at(a, 4), "ab\x01z", 4);
    CHECK(sl::read_cstr(m.reader(), a, out, sizeof out) && !std::strcmp(out, "ab?z"));
    uint64_t b = m.alloc(0x40);
    std::memset(m.at(b, 0x40), 'x', 0x40);
    CHECK(sl::read_cstr(m.reader(), b, out, sizeof out) && std::strlen(out) == 15 && !std::strcmp(out + 12, "..."));
    CHECK(!sl::read_cstr(m.reader(), 0, out, sizeof out) && !sl::read_cstr(m.reader(), 0xdead0000, out, sizeof out));
    CHECK(sl::name_equal("Ab", "aB") && !sl::name_equal("ab", "abc") && !sl::name_equal("", "a"));
    namespace bp = runtime::build_proof;
    uint64_t v[2];
    CHECK(sl::world_task_vtables(bp::Build::steam_1_0_145, v) && v[0] == 0x57e8ba0 && v[1] == 0x5a8f650);
    CHECK(!sl::world_task_vtables(bp::Build::ea_1_0_145, v) && !sl::world_task_vtables(bp::Build::kb, v));
}

static void spawn_vtables()
{
    namespace bp = runtime::build_proof;
    CHECK(sl::spawn_vtable_rva(bp::Build::steam_1_0_145) == 0x58628b0);
    CHECK(sl::spawn_vtable_rva(bp::Build::ea_1_0_145) == 0x5974bd0);
    CHECK(sl::spawn_vtable_rva(bp::Build::kb) == 0);
    CHECK(sl::spawn_vtable_rva(bp::Build::ea) == 0);
    CHECK(sl::spawn_vtable_rva(bp::Build::unknown) == 0);
}

struct Load {
    Mem m;
    IdMap map{m, 63, 32, 0};
    uint64_t at = m.alloc(0x400), state = m.alloc(0x1000), holder = m.alloc(0x200);

    Load()
    {
        m.put<uint32_t>(at + sl::kState, 1);
        for (uint64_t f : {sl::kLoad0c, sl::kAssets, sl::kLoad14, sl::kLoad18, sl::kSubtasks, sl::kLoadCutscene, sl::kLoad24})
            m.put<uint32_t>(at + f, 2);
        m.put<uint8_t>(at + sl::kLoad10c, 1);
        m.put<uint8_t>(at + sl::kLoadThumbsDone, 1);
        m.put<uint8_t>(at + sl::kLoadSpawnMade, 1);
        m.put<uint64_t>(at + sl::kIdSystem, map.sys);
        m.put<uint64_t>(state + sl::kStateLoaderHolder, holder);
        m.put<uint64_t>(holder + sl::kStateLoader, at);
    }

    void ids(uint64_t from, uint64_t to, const std::vector<uint32_t> &list)
    {
        uint64_t p = m.alloc(list.size() * 4 + 4);
        for (size_t i = 0; i < list.size(); i++)
            m.put<uint32_t>(p + i * 4, list[i]);
        m.put<uint64_t>(at + from, p);
        m.put<uint64_t>(at + to, p + list.size() * 4);
    }

    uint64_t now = 100000, tick_age = 0;
    bool probed = true;

    std::string summary(bool proven = true, uint64_t object = 0)
    {
        static sl::LoadWait w;
        sl::read_load_wait(m.reader(), at, w);
        char out[768];
        sl::Seen tick{probed, at, now - tick_age, 1};
        sl::load_summary(sl::read_load_state(m.reader(), object), w, tick, now, proven, out, sizeof out);
        return out;
    }
};

static void load_waits()
{
    {
        Load l;
        l.map.insert(0x111, 1);
        l.map.row(1, 2);
        l.map.insert(0x222, 2);
        l.map.row(2, 1);
        l.ids(sl::kLoadGridBegin, sl::kLoadGridEnd, {0x111, 0x222, 0x333});
        l.m.put<uint8_t>(l.at + sl::kLoadThumbsDone, 0);
        CHECK(l.summary() == "session load: waiting for 2 of 3 grid thumbnails (+0x168) not ready (first 0x00000222) "
                             "[Sess_Loader_Update last ran 0.0 s ago]\n");
        l.tick_age = 61000;
        CHECK(l.summary() == "session load: what it waits for is unknown (the loader is not ticking); its fields show: 2 of 3 "
                             "grid thumbnails (+0x168) not ready (first 0x00000222) [Sess_Loader_Update last ran 61.0 s ago]\n");
        l.probed = false;
        CHECK(has(l.summary().c_str(), "waiting for 2 of 3 grid thumbnails"));
        CHECK(has(l.summary().c_str(), "[Sess_Loader_Update is not probed]"));

        static sl::LoadWait w;
        sl::read_load_wait(l.m.reader(), l.at, w);
        CHECK(w.grid.read && w.grid.total == 3 && w.grid.ready == 1 && w.grid.unknown == 0);
        CHECK(w.grid.id[0].ready() && w.grid.id[1].state == 1 && w.grid.id[2].where == sl::Missing);
        char out[4096];
        sl::load_text(sl::read_load_state(l.m.reader(), l.state), w, true, out, sizeof out, nullptr);
        CHECK(has(out, "ready flag +0xdf4 0"));
        CHECK(has(out, "3 id(s), 1 report 2, 0 not readable"));
        CHECK(has(out, "00000222=1"));
        CHECK(has(out, "00000333=none"));
        sl::load_text(sl::read_load_state(l.m.reader(), 0), w, false, out, sizeof out, nullptr);
        CHECK(has(out, "fields not decoded on this build"));
        CHECK(!has(out, "00000222"));
    }
    {
        Load l;
        l.map.insert(0x444, 4);
        l.map.row(4, 1);
        l.ids(sl::kLoadSpawnBegin, sl::kLoadSpawnEnd, {0x444});
        l.m.put<uint8_t>(l.at + sl::kLoadSpawnMade, 0);
        CHECK(has(l.summary().c_str(), "waiting for 1 of 1 vehicle thumbnails (+0x1a8) not ready (first 0x00000444) ["));
    }
    {
        Load l;
        l.m.put<uint32_t>(l.at + sl::kLoadCutscene, 1);
        l.m.put<uint8_t>(l.at + sl::kLoadCutsceneOn, 1);
        l.m.put<uint32_t>(l.at + sl::kLoadCutsceneStep, 1);
        CHECK(has(l.summary().c_str(), "session load: waiting for cutscene preparation, step +0x21c 1 (the cutscene manager is "
                                       "preparing scenes) ["));
    }
    {
        Load l;
        CHECK(has(l.summary().c_str(), "unknown (every loader field is met and the +0x1d8 sub-task list is empty)"));
        uint64_t tasks = l.m.alloc(32);
        l.m.put<uint64_t>(l.at + sl::kListCBegin, tasks);
        l.m.put<uint64_t>(l.at + sl::kListCEnd, tasks + 32);
        CHECK(has(l.summary().c_str(), "the 2 +0x1d8 sub-task(s) were not asked"));
        l.tick_age = 61000;
        CHECK(has(l.summary().c_str(), "unknown (the loader is not ticking; every loader field is met; the 2 +0x1d8"));
        l.m.put<uint64_t>(l.at + sl::kListCEnd, tasks);
        CHECK(has(l.summary().c_str(), "unknown (the loader is not ticking; every loader field is met and the +0x1d8 sub-task "
                                       "list is empty)"));
        l.tick_age = 0;
        l.m.put<uint64_t>(l.at + sl::kListCEnd, tasks - 16);
        CHECK(has(l.summary().c_str(), "sub-task list is not readable"));
        l.m.put<uint8_t>(l.at + sl::kLoadThumbsDone, 0);
        CHECK(has(l.summary().c_str(), "why is unknown (the +0x168 list is empty)"));
        l.m.put<uint64_t>(l.at + sl::kLoadGridEnd, 3);
        CHECK(has(l.summary().c_str(), "why is unknown (the +0x168 list is not readable)"));
        l.m.put<uint8_t>(l.at + sl::kLoadThumbsDone, 1);
        CHECK(has(l.summary(false).c_str(), "unknown"));
        CHECK(has(l.summary(true, l.state).c_str(), "every loader field is met"));
        l.m.put<uint8_t>(l.state + sl::kStateReady, 1);
        CHECK(has(l.summary(true, l.state).c_str(), "ready flag (+0xdf4) is set"));
        l.m.put<uint8_t>(l.state + sl::kStateReady, 0);
        l.m.put<uint32_t>(l.at + sl::kState, 2);
        CHECK(has(l.summary(true, l.state).c_str(), "the loader is done"));
        l.m.put<uint32_t>(l.at + sl::kState, 5);
        CHECK(has(l.summary().c_str(), "unknown (the loader's state +0x8 is 5, not 1)"));
        l.at = 0x7000000000ull;
        CHECK(has(l.summary().c_str(), "not readable"));
        l.at = 0;
        CHECK(has(l.summary().c_str(), "no session loader seen"));
    }
    {
        sl::Seen update{true, 0x1000, 50, 1}, unload{true, 0x2000, 40, 1}, tick{true, 0x3000, 60, 1};
        uint64_t other = 0;
        CHECK(sl::pick(update, unload, tick, other) == 0x3000 && other == 0x1000);
        tick.ms = 45;
        CHECK(sl::pick(update, unload, tick, other) == 0x1000 && other == 0x2000);
        CHECK(sl::pick(sl::Seen{}, sl::Seen{}, tick, other) == 0x3000 && other == 0);
    }
}

int main()
{
    spawn_vtables();
    lookups(63, 32, 0);
    lookups(255, 16, 1);
    lookups(31, 32, 0);
    unreadable();
    rows();
    endless_probe();
    capture_stuck();
    capture_done_and_states();
    frontend_gate();
    blind_stop();
    verdicts();
    capped();
    not_proven();
    unreadable_loader();
    probes();
    unload_gates_spawning();
    decal_waits();
    decal_waits_full_report();
    gate_verdicts();
    unload_unreadable();
    world_tasks();
    world_unreadable();
    world_loose();
    world_names();
    load_waits();
    if (g_fail) {
        std::printf("session_loader: %d failure(s)\n", g_fail);
        return 1;
    }
    std::printf("session_loader: ok\n");
    return 0;
}
