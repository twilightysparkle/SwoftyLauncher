#include "core/guards/engine/ui_slots_logic.hpp"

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

namespace us = runtime::ui_slots;

struct List {
    uint64_t unused = 0;
    const uintptr_t *begin = nullptr, *end = nullptr;
};

struct Node {
    alignas(8) uint8_t bytes[0x1b0] = {};
    std::vector<uintptr_t> children;
    List list;

    uintptr_t at() { return reinterpret_cast<uintptr_t>(bytes); }
    uintptr_t &slot() { return *reinterpret_cast<uintptr_t *>(bytes + us::NODE_SLOT); }
    void adopt(std::vector<uintptr_t> of)
    {
        children = of;
        list.begin = children.data();
        list.end = children.data() + children.size();
        *reinterpret_cast<List **>(bytes + us::NODE_CHILDREN) = &list;
    }
};

int main()
{
    CHECK(us::fits(0) && us::fits(65535), "a 16-bit index fits");
    CHECK(!us::fits(65536), "slot 65536 does not");

    Node kept, first, second, under;
    first.adopt({under.at()});
    for (Node *n : {&kept, &first, &second, &under})
        n->slot() = 0x1234;
    uintptr_t children[] = {kept.at(), first.at(), second.at()};
    uint8_t slot[16] = {};
    slot[us::SLOT_CHILD_COUNT] = 3;

    CHECK(us::drop(children + 1, children + 3, slot, 1) == 3, "the children that are left and what is under them are dropped");
    CHECK(slot[us::SLOT_CHILD_COUNT] == 1, "the node keeps the children before them");
    CHECK(kept.slot() == 0x1234, "a kept child keeps its slot");
    CHECK(!first.slot() && !second.slot() && !under.slot(), "a dropped element points at no slot");
    CHECK(us::drop(children + 3, children + 3, slot, 3) == 0, "nothing left drops nothing");

    us::Tally tally;
    uint64_t n = 0;
    CHECK(tally.hit(n) && tally.hit(n) && tally.hit(n) && n == 3, "the first three stops are logged");
    CHECK(!tally.hit(n), "the fourth is not");
    tally.stopped = 599;
    CHECK(tally.hit(n) && n == 600, "every 600th is");

    us::Notice notice;
    notice.opened(100);
    CHECK(notice.due(1000), "the first drop is told");
    CHECK(!notice.due(1001) && !notice.due(90000), "once for the opening");
    notice.opened(1200);
    CHECK(!notice.due(1300), "an opening reported just after its own drop does not tell twice");
    notice.opened(60000);
    CHECK(notice.due(60001), "the next opening is told again");

    const std::string two =
        "TV Timing Tower and Broadcast Eras together make the Track Position list too big for HUD customisation. ";
    CHECK(us::body(two + "Turn TV Timing Tower or Broadcast Eras off in this profile before you open it") ==
              "Some parts of this screen aren't shown: TV Timing Tower and Broadcast Eras together are too big for it. Turn TV "
              "Timing Tower or Broadcast Eras off in the launcher to see them all.",
          "the add-ons and the ones to turn off are named");
    CHECK(us::body(two + "Turn some of TV Timing Tower and Broadcast Eras off in this profile before you open it") ==
              "Some parts of this screen aren't shown: TV Timing Tower and Broadcast Eras together are too big for it. Turn some "
              "of them off in the launcher to see them all.",
          "when turning one off is not enough it asks for some of them");
    CHECK(
        us::body("TV Timing Tower makes the Track Position list too big. Turn TV Timing Tower off in this profile") ==
            "Some parts of this screen aren't shown: TV Timing Tower is too big for it. Turn TV Timing Tower off in the launcher "
            "to see them all.",
        "one add-on is named alone");
    CHECK(us::body("") == "Some parts of this screen aren't shown: your add-ons make it too big. Turn some add-ons off in the "
                          "launcher to see them all.",
          "without the build's text no add-on is named");

    printf("%s\n", failures ? "FAILED" : "all passed");
    return failures ? 1 : 0;
}
