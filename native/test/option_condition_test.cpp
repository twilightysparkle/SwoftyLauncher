// Host-native unit test for the core's restriction condition guard (native/src/core/guards/session/option_condition_logic.hpp).
// Built and run by native/test/run_tests.sh option_condition.

#include "core/guards/session/option_condition_logic.hpp"

#include <cstdio>
#include <cstring>
#include <string>

namespace oc = runtime::option_condition;

int failures = 0;

void expect(bool ok, const char *what)
{
    if (!ok) {
        std::printf("FAIL %s\n", what);
        failures++;
    }
}

int main()
{
    expect(oc::known_kind(0) && oc::known_kind(1), "the mask and the range are the game's kinds");
    expect(!oc::known_kind(2) && !oc::known_kind(0xff), "every other index is one the game throws on");

    const uintptr_t begin = 0x1000, end = begin + 3 * oc::ENTRY_STRIDE;
    expect(oc::index_of(begin, begin, end) == 0, "first entry");
    expect(oc::index_of(begin + 2 * oc::ENTRY_STRIDE, begin, end) == 2, "last entry");
    expect(oc::index_of(end, begin, end) == -1, "past the end");
    expect(oc::index_of(begin - oc::ENTRY_STRIDE, begin, end) == -1, "before the list");
    expect(oc::index_of(begin + 8, begin, end) == -1, "not on an entry");
    expect(oc::index_of(begin, 0, 0) == -1, "no list");

    const uintptr_t second = begin + oc::ENTRY_STRIDE, elsewhere = 0x9000;
    expect(!oc::moved(second, end, begin, end, begin), "the list the walk started on");
    expect(!oc::moved(second, end, begin, end + oc::ENTRY_STRIDE, begin), "grown where it is");
    expect(oc::moved(second, end, elsewhere, elsewhere + 4 * oc::ENTRY_STRIDE, begin), "moved elsewhere");
    expect(oc::moved(second, end, elsewhere, elsewhere + 4 * oc::ENTRY_STRIDE, 0), "moved, start not recorded");
    expect(oc::moved(second, end, begin - oc::ENTRY_STRIDE, end + oc::ENTRY_STRIDE, begin), "a new block around the old entry");
    expect(oc::moved(second, end, begin, end - oc::ENTRY_STRIDE, begin), "shrunk under the walk");
    expect(oc::moved(second, end, 0, 0, begin), "emptied");

    int reads = 0;
    uint8_t kind = 0;
    auto read_kind = [&] {
        reads++;
        return kind;
    };
    expect(oc::step(second, end, begin, end, begin, read_kind) == oc::Step::run, "a mask entry runs");
    kind = 7;
    expect(oc::step(second, end, begin, end, begin, read_kind) == oc::Step::skip, "another kind is skipped");
    reads = 0;
    kind = 1;
    expect(oc::step(second, end, elsewhere, elsewhere + oc::ENTRY_STRIDE, begin, read_kind) == oc::Step::leave,
           "a moved list leaves the walk, whatever the freed block holds");
    expect(!reads, "nothing is read from a freed block");

    expect(oc::redirect(oc::Step::run, 0x100, 0x200) == 0, "the game's code runs");
    expect(oc::redirect(oc::Step::skip, 0x100, 0x200) == 0x100, "a skip goes to the next entry");
    expect(oc::redirect(oc::Step::leave, 0x100, 0x200) == 0x200, "a moved list goes to the exit");

    oc::Walks walks;
    expect(walks.first_begin(0x500, end, begin, begin) == begin, "first entry records the start");
    expect(walks.first_begin(0x400, 0x3000 + oc::ENTRY_STRIDE, 0x3000, 0x3000) == 0x3000, "a deeper walk");
    expect(walks.first_begin(0x500, end, second, elsewhere) == begin, "the outer walk keeps its start");
    expect(walks.first_begin(0x500, end + 1, second, begin) == 0, "another walk in the same frame");
    expect(walks.first_begin(0x600, end, second, begin) == 0, "not recorded");

    std::array<uint8_t, 0x100> code{};
    const uintptr_t base = 0x7000;
    const uint8_t head[] = {0x49, 0x83, 0xc5, 0x48, 0x49, 0x39, 0xed, 0x0f, 0x84, 0x40, 0x00, 0x00, 0x00};
    std::memcpy(code.data(), head, sizeof head);
    std::memcpy(code.data() + 0x4d, oc::EXIT_CODE.data(), oc::EXIT_CODE.size());
    auto read = [&](uintptr_t from, auto &to) {
        if (from < base || from - base + to.size() > code.size())
            return false;
        std::memcpy(to.data(), code.data() + (from - base), to.size());
        return true;
    };
    expect(oc::loop_exit(base, read) == base + 0x4d, "the exit is where the loop's branch goes");
    code[0x4d] = 0x90;
    expect(oc::loop_exit(base, read) == 0, "other code at the exit");
    code[0x4d] = 0x4c;
    code[7] = 0x90;
    expect(oc::loop_exit(base, read) == 0, "no branch where it should be");

    oc::Lifted lifted;
    expect(std::string(lifted.has(0x10)) == "no", "nothing lifted");
    lifted.mark(0x10);
    lifted.mark(0x10);
    lifted.mark(0);
    expect(std::string(lifted.has(0x10)) == "yes", "lifted option");
    expect(std::string(lifted.has(0x20)) == "no", "another option");
    expect(std::string(lifted.has(0)) == "no", "no option");
    for (uintptr_t i = 1; i <= oc::MAX_LIFTED; i++)
        lifted.mark(0x1000 + i);
    expect(std::string(lifted.has(0x10)) == "yes", "kept when full");
    expect(std::string(lifted.has(0x20)) == "unknown", "a full table cannot say no");

    oc::ReplayRead replay;
    expect(replay.text(5000) == "not watched on this build", "no replay wrapper");
    replay.watched = true;
    expect(replay.text(5000) == "none read since the game started", "no replay");
    replay.reading = 1;
    expect(replay.text(5000) == "being read now", "during the read");
    replay.reading = 0;
    replay.read_ms = 2000;
    expect(replay.text(12500) == "last read 10 s ago", "after the read");

    oc::Seen seen;
    expect(seen.fresh(1, 2), "first time");
    expect(!seen.fresh(1, 2), "once per entry");
    expect(seen.fresh(1, 3), "another entry");
    for (uintptr_t i = 0; i < oc::MAX_LOGGED; i++)
        seen.fresh(2, i);
    expect(!seen.fresh(3, 3), "capped");

    if (!failures)
        std::printf("option_condition: all checks passed\n");
    return failures ? 1 : 0;
}
