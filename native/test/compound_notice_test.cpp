#include "core/guards/session/compound_notice_logic.hpp"

#include <cstdio>
#include <vector>

static int failures;

#define CHECK(cond, msg)                                                                                                         \
    do {                                                                                                                         \
        if (cond) {                                                                                                              \
            printf("ok  : %s\n", msg);                                                                                           \
        } else {                                                                                                                 \
            printf("FAIL: %s\n", msg);                                                                                           \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

int main()
{
    namespace cn = runtime::compound_notice;

    const uint64_t entry = 0x7ff612340000ull;
    CHECK(cn::message_unreadable(0, 0, 1), "a message the lookup left with no entry is skipped");
    CHECK(cn::message_unreadable(0, 0, 0), "the same message is skipped in mode 0");
    CHECK(!cn::message_unreadable(0, entry, 1), "a message with an entry runs the game's code");
    CHECK(!cn::message_unreadable(entry, entry, 0), "a message with both pointers runs the game's code in mode 0");
    CHECK(cn::message_unreadable(0, entry, 0), "mode 0 also reads the pointer at +0x08, so a message without it is skipped");
    CHECK(cn::message_unreadable(entry, 0, 0), "a message without the entry pointer at +0x10 is skipped in mode 0");

    uint8_t message[24] = {0xff, 0xff, 0xff, 0xff};
    CHECK(cn::message_unreadable(message, 1), "the lookup's not found message (id -1, zeros) is skipped");
    CHECK(cn::message_unreadable(message, 0), "the not found message is skipped in mode 0");
    std::memcpy(message + cn::ARGS_AT, &entry, sizeof entry);
    CHECK(!cn::message_unreadable(message, 1), "a message whose +0x10 holds an entry runs the game's code");
    CHECK(cn::message_unreadable(message, 0), "mode 0 still needs +0x08");
    std::memcpy(message + cn::FIRST_ARG_AT, &entry, sizeof entry);
    CHECK(!cn::message_unreadable(message, 0), "a message with +0x08 and +0x10 runs the game's code in mode 0");
    CHECK(cn::message_unreadable(nullptr, 1), "no message is skipped");

    std::vector<uint8_t> code(0x400, 0xcc);
    CHECK(cn::epilogue_offset(code.data(), code.size()) == SIZE_MAX, "code without the epilogue finds none");
    std::memcpy(code.data() + 0x3e4, cn::EPILOGUE, sizeof cn::EPILOGUE);
    CHECK(cn::epilogue_offset(code.data(), code.size()) == 0x3e4, "the epilogue is found at its offset");
    std::memcpy(code.data() + 0x3f8, cn::EPILOGUE, sizeof cn::EPILOGUE);
    CHECK(cn::epilogue_offset(code.data(), code.size()) == 0x3e4, "the first epilogue after the site wins");
    CHECK(cn::epilogue_offset(code.data() + 0x3e4, sizeof cn::EPILOGUE) == 0, "an epilogue at the very start is found");
    CHECK(cn::epilogue_offset(code.data() + 0x3e4, sizeof cn::EPILOGUE - 1) == SIZE_MAX, "a cut off epilogue is not found");

    cn::Tally tally;
    CHECK(tally.first(), "the first skip is logged");
    CHECK(!tally.first(), "later skips are not logged");
    CHECK(tally.skipped.load() == 2, "every skip is counted");

    printf("%s\n", failures ? "FAILED" : "all passed");
    return failures ? 1 : 0;
}
