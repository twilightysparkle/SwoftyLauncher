#pragma once

#include "core/runtime/build_proof.hpp"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <span>

// Function-scoped accessors (lanes/COMMON.md "Shared mechanisms" item 7 in the GT3 repo): an accessor that sits inside
// a function with a verified binding names that binding and, per game build, the offset of the instruction's first byte
// in the function and the instruction's whole bytes, instead of a site binding of its own. relocate.cpp resolves the
// function, takes the running build's row and compares the bytes there before the plan writes anything; this header
// holds the row lookup and the comparison, with no Windows calls, so the host unit test runs them.
namespace swofty_core::capacity {

using Build = runtime::build_proof::Build;

inline constexpr size_t MAX_INSTRUCTION = 15;

struct FnAt {
    Build build = Build::unknown;
    uint32_t offset = 0;
    // The whole instruction as hex, spaces allowed: "48 8b 8c 0e 38 09 00 00".
    const char *bytes = nullptr;
};

struct FnSite {
    const char *function = nullptr;
    std::span<const FnAt> at;
};

struct Instruction {
    bool ok = false;
    uint8_t length = 0;
    uint8_t bytes[MAX_INSTRUCTION] = {};
};

constexpr int hex_digit(char c)
{
    if (c >= '0' && c <= '9')
        return c - '0';
    if (c >= 'a' && c <= 'f')
        return c - 'a' + 10;
    if (c >= 'A' && c <= 'F')
        return c - 'A' + 10;
    return -1;
}

constexpr Instruction parse_instruction(const char *hex)
{
    Instruction out;
    if (!hex)
        return out;
    int high = -1;
    for (const char *p = hex; *p; p++) {
        if (*p == ' ') {
            if (high >= 0)
                return out;
            continue;
        }
        int v = hex_digit(*p);
        if (v < 0)
            return out;
        if (high < 0) {
            high = v;
            continue;
        }
        if (out.length == MAX_INSTRUCTION)
            return Instruction{};
        out.bytes[out.length++] = uint8_t(high * 16 + v);
        high = -1;
    }
    out.ok = high < 0 && out.length > 0;
    return out;
}

// True when every row of a site's table names a known build once and its bytes parse as one instruction's (1 to 15
// bytes of hex). The plans file holds a static_assert of it per table, so a typo in the bytes fails the build.
constexpr bool fn_table_ok(std::span<const FnAt> at)
{
    if (at.empty())
        return false;
    for (size_t i = 0; i < at.size(); i++) {
        if (at[i].build == Build::unknown || !parse_instruction(at[i].bytes).ok)
            return false;
        for (size_t j = 0; j < i; j++)
            if (at[j].build == at[i].build)
                return false;
    }
    return true;
}

// The row of the running build, or nullptr when the site has none (an unknown build never has one).
constexpr const FnAt *fn_at(const FnSite &f, Build running)
{
    if (running == Build::unknown)
        return nullptr;
    for (const FnAt &a : f.at)
        if (a.build == running)
            return &a;
    return nullptr;
}

struct FnResolved {
    uint64_t at = 0;
    uint8_t length = 0;
    // Why the site cannot be used, or nullptr.
    const char *error = nullptr;
};

// Where a function-scoped accessor lives on the running build. function is the binding's resolved address (0 when it
// does not resolve); code holds the `available` readable bytes at function + offset (nullptr when unreadable).
inline FnResolved fn_resolve(const FnSite &f, Build running, uint64_t function, const uint8_t *code, size_t available)
{
    FnResolved r;
    if (!function) {
        r.error = "its function does not resolve";
        return r;
    }
    const FnAt *row = fn_at(f, running);
    if (!row) {
        r.error = running == Build::unknown ? "the running build is not one the plan knows"
                                            : "the plan has no offset in its function for the running build";
        return r;
    }
    Instruction want = parse_instruction(row->bytes);
    if (!want.ok) {
        r.error = "its instruction bytes are not hex";
        return r;
    }
    if (!code || available < want.length) {
        r.error = "its instruction is not readable";
        return r;
    }
    if (std::memcmp(code, want.bytes, want.length) != 0) {
        r.error = "the bytes at its offset are not the instruction the plan names";
        return r;
    }
    r.at = function + row->offset;
    r.length = want.length;
    return r;
}

}
