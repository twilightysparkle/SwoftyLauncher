// Host-native unit test for the core's blank UI element guard (native/src/core/guards/engine/blank_element_logic.hpp).
// Built and run by native/test/run_tests.sh blank_element.

#include "core/guards/engine/blank_element_logic.hpp"

#include <cstdio>
#include <cstring>

namespace be = runtime::blank_element;

static int failed = 0;

static bool anything(uintptr_t, size_t) { return true; }

static void define(uint8_t *def, const uint8_t *parent, const char *name, const char *type, uint32_t id)
{
    const uintptr_t above = reinterpret_cast<uintptr_t>(parent), named = reinterpret_cast<uintptr_t>(name);
    std::memcpy(def + be::DEF_PARENT, &above, sizeof above);
    std::memcpy(def + be::DEF_NAME, &named, sizeof named);
    std::strncpy(reinterpret_cast<char *>(def + be::DEF_TYPE), type, be::TYPE_BYTES);
    std::memcpy(def + be::DEF_ID, &id, sizeof id);
}

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    expect(be::has_no_factory(0), "a missed lookup leaves no factory");
    expect(!be::has_no_factory(0x145898620), "a found factory is called");
    expect(be::has_no_element(0), "a caller given no element stops");
    expect(!be::has_no_element(0x20000000), "one given an element goes on");

    uint8_t exit_bytes[] = {0x48, 0x89, 0xf0, 0x48, 0x83, 0xc4, 0x48, 0x5b, 0x5d, 0x5f,
                            0x5e, 0x41, 0x5c, 0x41, 0x5d, 0x41, 0x5e, 0x41, 0x5f, 0xc3};
    expect(be::is_exit(exit_bytes), "the function's return is recognised");
    exit_bytes[6] = 0x28;
    expect(!be::is_exit(exit_bytes), "a return for another frame size is refused");

    expect(0x14416352d + be::EXIT_FROM_SITE == 0x1441637b9, "the return on the database build");
    expect(0x144165afd + be::EXIT_FROM_SITE == 0x144165d89, "the return on Steam 26566308");

    static uint8_t root[be::DEF_BYTES], holder[be::DEF_BYTES], slots[3][be::DEF_BYTES];
    define(root, nullptr, "Scene Root", "eScene", 1);
    define(holder, root, "", "eStacker", 0);
    define(slots[0], holder, "icon", "eNull", 2);
    define(slots[1], holder, "", "", 0);
    define(slots[2], holder, "label", "eText", 3);
    const uintptr_t begin = reinterpret_cast<uintptr_t>(slots), end = begin + sizeof slots;
    std::memcpy(holder + be::DEF_CHILDREN, &begin, sizeof begin);
    std::memcpy(holder + be::DEF_CHILDREN + 8, &end, sizeof end);

    const be::Definition d = be::describe(reinterpret_cast<uintptr_t>(slots[1]), anything);
    expect(d.name.empty() && d.type.empty() && d.id == 0, "a blank definition has no name, type or id");
    expect(d.path == "Scene Root/(eStacker)", "the path names the definitions above it, an unnamed one by its type");
    expect(d.blank == 1 && d.siblings == 3, "one of its parent's three definitions is blank");
    const be::Definition named = be::describe(reinterpret_cast<uintptr_t>(slots[2]), anything);
    expect(named.name == "label" && named.type == "eText" && named.id == 3, "a named one is read whole");
    expect(be::describe(0, anything).path.empty(), "no definition, nothing to say");
    expect(be::describe(reinterpret_cast<uintptr_t>(slots[1]), [](uintptr_t, size_t) { return false; }).path.empty(),
           "unreadable memory is not read");

    be::Cases cases;
    expect(cases.first(be::case_key("a")), "the first case is logged");
    expect(!cases.first(be::case_key("a")), "once");
    expect(cases.first(be::case_key("b")), "another case has its own line");
    for (int i = 0; i < 64; i++)
        cases.first(uint64_t(i));
    expect(!cases.first(be::case_key("c")), "a full list logs no more");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
