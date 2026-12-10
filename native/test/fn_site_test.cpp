// Host-native unit test for the core's function-scoped capacity accessors (native/src/core/capacity/fn_site_logic.hpp).
// Built and run by native/test/run_tests.sh fn_site.
//
// The rows stand for the pit lane's vehicle record read in Game_PitLane_UpdateMovement, `mov rcx, [rsi+rcx+0x938]`
// (48 8b 8c 0e 38 09 00 00), at +0x2fd8 on the KB and EA builds and +0x2fe8 on both 1.0.145 builds.

#include "core/capacity/relocate_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <span>

namespace cap = swofty_core::capacity;
using cap::Build;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

constexpr cap::FnAt UM_2FD8[] = {
    {Build::kb, 0x2fd8, "48 8b 8c 0e 38 09 00 00"},
    {Build::ea, 0x2fd8, "488b8c0e38090000"},
    {Build::steam_1_0_145, 0x2fe8, "48 8b 8c 0e 38 09 00 00"},
};
static_assert(cap::fn_table_ok(UM_2FD8));
constexpr cap::FnSite UM{"Game_PitLane_UpdateMovement", UM_2FD8};

constexpr cap::FnAt TYPO[] = {{Build::kb, 0x2fd8, "48 8b 8c 0e 38 09 00 0"}};
constexpr cap::FnAt TWICE[] = {{Build::kb, 0x2fd8, "48"}, {Build::kb, 0x2fe8, "48"}};
constexpr cap::FnAt UNKNOWN[] = {{Build::unknown, 0x2fd8, "48"}};
constexpr cap::FnAt LONG[] = {{Build::kb, 0, "00000000000000000000000000000000"}};
static_assert(!cap::fn_table_ok(TYPO));
static_assert(!cap::fn_table_ok(TWICE));
static_assert(!cap::fn_table_ok(UNKNOWN));
static_assert(!cap::fn_table_ok(LONG));
static_assert(!cap::fn_table_ok(std::span<const cap::FnAt>{}));

constexpr cap::Accessor ROWS[] = {
    {.site = "Game_PitLane_UpdateMovement+0x2fd8", .field = cap::Field::disp, .old_value = 0x938, .fn = UM},
    {"site_Game_PitLane_Bound", cap::Field::imm, 0x1a, cap::VEHICLES - 1},
};

int main()
{
    {
        constexpr cap::Instruction i = cap::parse_instruction("48 8b 8c 0e 38 09 00 00");
        static_assert(i.ok && i.length == 8 && i.bytes[0] == 0x48 && i.bytes[3] == 0x0e && i.bytes[7] == 0);
        expect(cap::parse_instruction("488B8C0E38090000").length == 8, "upper case without spaces parses");
        expect(!cap::parse_instruction("").ok, "no bytes is refused");
        expect(!cap::parse_instruction(nullptr).ok, "a missing string is refused");
        expect(!cap::parse_instruction("48 8").ok, "an odd digit count is refused");
        expect(!cap::parse_instruction("4 8").ok, "a space inside a byte is refused");
        expect(!cap::parse_instruction("48 zz").ok, "a byte that is not hex is refused");
        expect(!cap::parse_instruction("00000000000000000000000000000000").ok, "sixteen bytes are more than an instruction");
        expect(cap::parse_instruction("000000000000000000000000000000").length == 15, "fifteen bytes are the most");
    }
    {
        expect(cap::fn_at(UM, Build::kb) == &UM_2FD8[0], "the KB row is found");
        expect(cap::fn_at(UM, Build::steam_1_0_145)->offset == 0x2fe8, "a build's own offset is found");
        expect(!cap::fn_at(UM, Build::ea_1_0_145), "a build without a row has none");
        expect(!cap::fn_at(UM, Build::unknown), "an unknown build has none");
        expect(!cap::fn_at(cap::FnSite{}, Build::kb), "a site without rows has none");
    }
    const uint8_t code[] = {0x48, 0x8b, 0x8c, 0x0e, 0x38, 0x09, 0x00, 0x00, 0x48, 0x85, 0xc9};
    const uint64_t fn = 0x1434b54c0;
    {
        cap::FnResolved r = cap::fn_resolve(UM, Build::kb, fn, code, sizeof code);
        expect(!r.error && r.at == fn + 0x2fd8 && r.length == 8, "the KB site is the function plus its offset");
        r = cap::fn_resolve(UM, Build::steam_1_0_145, fn, code, sizeof code);
        expect(!r.error && r.at == fn + 0x2fe8, "1.0.145 takes its own offset");
        r = cap::fn_resolve(UM, Build::ea, fn, code, sizeof code);
        expect(!r.error && r.at == fn + 0x2fd8, "a row without spaces matches too");
    }
    {
        cap::FnResolved r = cap::fn_resolve(UM, Build::kb, 0, code, sizeof code);
        expect(r.error && !std::strcmp(r.error, "its function does not resolve") && !r.at, "an unresolved function refuses");
        r = cap::fn_resolve(UM, Build::ea_1_0_145, fn, code, sizeof code);
        expect(r.error && std::strstr(r.error, "no offset"), "a build without a row refuses");
        r = cap::fn_resolve(UM, Build::unknown, fn, code, sizeof code);
        expect(r.error && std::strstr(r.error, "not one the plan knows"), "an unknown build refuses");
        r = cap::fn_resolve(UM, Build::kb, fn, nullptr, 0);
        expect(r.error && std::strstr(r.error, "not readable"), "unreadable code refuses");
        r = cap::fn_resolve(UM, Build::kb, fn, code, 7);
        expect(r.error && std::strstr(r.error, "not readable"), "fewer bytes than the instruction refuse");
        uint8_t other[sizeof code];
        std::memcpy(other, code, sizeof code);
        other[4] = 0x30;
        r = cap::fn_resolve(UM, Build::kb, fn, other, sizeof other);
        expect(r.error && std::strstr(r.error, "not the instruction"), "another displacement refuses");
        other[4] = 0x38;
        other[0] = 0xe9;
        r = cap::fn_resolve(UM, Build::kb, fn, other, sizeof other);
        expect(r.error && std::strstr(r.error, "not the instruction"), "a hook's jump at the site refuses");
        constexpr cap::FnAt BAD[] = {{Build::kb, 0, "48 8b 8c 0e 38 09 00 0"}};
        r = cap::fn_resolve(cap::FnSite{"f", BAD}, Build::kb, fn, code, sizeof code);
        expect(r.error && std::strstr(r.error, "not hex"), "a row with bad bytes refuses");
    }
    {
        expect(ROWS[0].fn.function && ROWS[0].value == cap::DERIVE, "a designated row keeps the derived value");
        expect(!ROWS[1].fn.function && ROWS[1].fn.at.empty(), "a positional row has no function");
    }
    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
