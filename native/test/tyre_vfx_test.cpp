// Host-native unit test for the core's tyre effect list guard (native/src/core/guards/session/tyre_vfx_logic.hpp).
// Built and run by native/test/run_tests.sh tyre_vfx.

#include "core/guards/session/tyre_vfx_logic.hpp"

#include <cstdio>
#include <cstring>
#include <map>

namespace tv = runtime::tyre_vfx;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

struct Mem {
    std::map<uint64_t, uint8_t> bytes;

    template <class T> void put(uint64_t at, const T &value)
    {
        uint8_t raw[sizeof(T)];
        std::memcpy(raw, &value, sizeof raw);
        for (size_t i = 0; i < sizeof raw; i++)
            bytes[at + i] = raw[i];
    }

    template <class T> bool read(uint64_t at, T &out)
    {
        uint8_t raw[sizeof(T)];
        for (size_t i = 0; i < sizeof raw; i++) {
            auto it = bytes.find(at + i);
            if (it == bytes.end())
                return false;
            raw[i] = it->second;
        }
        std::memcpy(&out, raw, sizeof raw);
        return true;
    }
};

constexpr uint64_t VISUAL = 0x1000, HOLDER = 0x2000, STATE = 0x3000, A = 0x4000, B = 0x5000, LISTS = 0x6000, OWNER = 0x7000;
constexpr uint32_t WHEEL = 3;

static Mem game(uint64_t begin, uint64_t end)
{
    Mem m;
    m.put<uint64_t>(VISUAL + tv::HOLDERS + WHEEL * 8, HOLDER);
    m.put<uint64_t>(HOLDER + tv::HOLDER_STATE, STATE);
    m.put<uint64_t>(HOLDER + tv::HOLDER_LISTS, LISTS);
    m.put<uint64_t>(STATE + tv::STATE_FLAG_A, A);
    m.put<uint64_t>(A + tv::STATE_FLAG_B, B);
    m.put<uint8_t>(B + tv::STATE_FLAG, 1);
    m.put<uint64_t>(STATE + tv::STATE_PENDING, 0);
    m.put<uint64_t>(STATE + tv::STATE_PENDING + 8, 0);
    m.put<uint64_t>(LISTS + tv::LISTS_OUTER, OWNER);
    m.put<uint64_t>(OWNER + tv::OUTER_BEGIN, begin);
    m.put<uint64_t>(OWNER + tv::OUTER_BEGIN + 8, end);
    return m;
}

static tv::Check run(Mem m, uint32_t vehicle = 19, uint64_t fifth = 0x9000)
{
    return tv::check(m, vehicle, WHEEL, VISUAL, fifth);
}

int main()
{
    expect(run(game(0x8000, 0x8060)).verdict == tv::Verdict::run, "a list of three items runs the game's code");
    expect(run(game(0, 0)).verdict == tv::Verdict::run, "an empty list runs the game's code");
    expect(run(game(0x8000, 0x8000)).verdict == tv::Verdict::run, "an empty list with storage runs the game's code");
    expect(run(game(0x8000, 0x8000 + tv::MOST_ITEMS * 0x20)).verdict == tv::Verdict::run, "the limit itself is kept");

    auto broken = [](uint64_t begin, uint64_t end, tv::Shape shape) {
        tv::Check c = run(game(begin, end));
        return c.verdict == tv::Verdict::broken && c.shape == shape && c.owner == OWNER && c.begin == begin && c.end == end;
    };
    expect(broken(0x8000, 0x7fe0, tv::Shape::backwards), "an end below the beginning is skipped");
    expect(broken(0, 0x61dc396bbcd9c69a, tv::Shape::no_begin), "the reported list is skipped");
    expect(broken(0x8000, 0x8021, tv::Shape::ragged), "a partial item is skipped");
    expect(broken(0x8000, 0x8000 + (tv::MOST_ITEMS + 1) * 0x20, tv::Shape::too_long), "a count above the limit is skipped");

    const uint64_t links[] = {VISUAL + tv::HOLDERS + WHEEL * 8,
                              HOLDER + tv::HOLDER_STATE,
                              STATE + tv::STATE_FLAG_A,
                              A + tv::STATE_FLAG_B,
                              B + tv::STATE_FLAG,
                              HOLDER + tv::HOLDER_LISTS,
                              STATE + tv::STATE_PENDING,
                              LISTS + tv::LISTS_OUTER,
                              OWNER + tv::OUTER_BEGIN};
    bool all = true;
    for (uint64_t at : links) {
        Mem m = game(0, 0x40);
        m.bytes.erase(at);
        all = all && run(m).verdict == tv::Verdict::unread;
    }
    expect(all, "a failed read anywhere on the way is not a reason to skip");

    expect(run(game(0, 0x40), 0xff).verdict == tv::Verdict::run, "the game returns for vehicle 0xff");
    expect(run(game(0, 0x40), 19, 0).verdict == tv::Verdict::run, "the game returns for a null fifth argument");
    Mem off = game(0, 0x40);
    off.put<uint8_t>(B + tv::STATE_FLAG, 0);
    expect(run(off).verdict == tv::Verdict::run, "no loop with the flag off");
    Mem built = game(0, 0x40);
    built.put<uint64_t>(STATE + tv::STATE_PENDING + 8, 8);
    expect(run(built).verdict == tv::Verdict::run, "no loop once the part list is built");

    tv::Switches both = tv::switches(nullptr, nullptr);
    expect(both.guard && both.probe && both.hook(), "both on");
    tv::Switches no_guard = tv::switches("0", nullptr), no_probe = tv::switches(nullptr, "off"), none = tv::switches("off", "0");
    expect(!no_guard.guard && no_guard.probe && no_guard.hook(), "the probe runs without the guard");
    expect(no_probe.guard && !no_probe.probe && no_probe.hook(), "the guard runs without the probe");
    expect(!none.guard && !none.probe && !none.hook(), "with both off nothing is hooked");

    static tv::Told told;
    expect(told.first(19, 3, 5), "the first skip of a wheel is logged");
    expect(!told.first(19, 3, 5), "the same wheel is not logged again");
    expect(told.first(19, 2, 5) && told.first(18, 3, 5), "another wheel and another vehicle are logged");
    expect(told.first(19, 3, 6), "the next session logs it again");
    expect(told.first(0, 0, 0), "session 0 is a session");
    return failed ? 1 : 0;
}
