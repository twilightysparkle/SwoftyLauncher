#pragma once

#include "core/capacity/capacity.hpp"
#include "core/capacity/extension_logic.hpp"
#include "core/capacity/fn_site_logic.hpp"
#include "core/runtime/build_proof.hpp"

#include <array>
#include <climits>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <span>

// Relocation plans: grow an owner object or move part of a static array to a core block, and patch every instruction
// that addresses the moved bytes (lanes/COMMON.md "Shared mechanisms" in the GT3 repo; native/README.md "Capacity
// relocations"). This header holds the plan types and the arithmetic, with no Windows or decoder calls, so the host
// unit test runs it; relocate.cpp resolves, decodes and writes.
namespace swofty_core::capacity {

enum class Field : uint8_t {
    disp,
    disp8,
    rip,
    imm,
    imm_wide,
    // Extension table sites (extension_logic.hpp, lanes/COMMON.md item 11).
    ext_count,
    ext_index,
    ext_scaled,
    ext_step,
    ext_end,
};

enum class OwnerKind : uint8_t {
    heap,
    image,
};

inline constexpr int64_t DERIVE = INT64_MIN;
inline constexpr size_t MAX_MOVES = 16;
inline constexpr size_t ERROR_SIZE = 160;

struct Owner {
    OwnerKind kind = OwnerKind::heap;
    const char *binding = nullptr;
    uint32_t size = 0;
    uint32_t keep = 0;
    const char *instance = nullptr;

    static constexpr Owner heap(const char *size_site, uint32_t size, uint32_t keep = 0, const char *instance = nullptr)
    {
        return {OwnerKind::heap, size_site, size, keep, instance};
    }

    static constexpr Owner image(const char *global, uint32_t size) { return {OwnerKind::image, global, size, 0, nullptr}; }
};

struct Move {
    uint32_t from = 0;
    uint32_t to = 0;
    uint32_t size = 0;
};

struct Accessor {
    const char *site = nullptr;
    Field field = Field::disp;
    int64_t old_value = 0;
    // The new value, DERIVE to take it from the plan. On an ext_scaled row: the instruction's own displacement when it is
    // not the table offset old_value names, because its base register already holds owner + (old_value - value), such as
    // `mov rdx, [rbx + rcx]` after `lea rbx, [rsi + 0xb0]` (old_value 0xb0, value 0).
    int64_t value = DERIVE;
    // A function-scoped accessor (fn_site_logic.hpp): set, it places the instruction and site is only its log label.
    FnSite fn = {};
};

// The rip-relative instructions a build is expected to hold toward one owner offset (lanes/COMMON.md item 5): the scan
// confirms exactly `refs` of them on that build or the plan is refused. A build the list does not name refuses too.
struct ScanCount {
    runtime::build_proof::Build build = runtime::build_proof::Build::unknown;
    uint32_t refs = 0;
};

// Every rip-relative instruction of the game's code section that addresses owner + offset (an image owner only), found
// at apply and patched as a Field::rip accessor of old value `offset` (rip_scan_logic.hpp holds the rule).
struct Scan {
    uint32_t offset = 0;
    std::span<const ScanCount> counts;
};

struct Plan {
    const char *name = nullptr;
    const char *env = nullptr;
    Owner owner;
    std::span<const Move> moves;
    std::span<const Accessor> accessors;
    std::span<const Scan> scans = {};
    // Runs once every field is written and every hook enabled, with the owner's old address and its block: a plan whose
    // old owner other code keeps reading installs what keeps that copy current here. False undoes the plan (commit()).
    bool (*finish)(uint64_t owner, uint64_t block) = nullptr;
    // The name of a plan listed before this one that must have applied first (lanes/COMMON.md item 9), or none.
    const char *after = nullptr;
    // Tables whose ids past their stock capacity live at the end of the grown owner (lanes/COMMON.md item 11).
    std::span<const Extension> extensions = {};
    // A site on the instruction after the owner's allocation call, rax the new owner: the extensions are zeroed there.
    const char *ready = nullptr;
    // Runs at code_first, before the layout, once the plan's env leaves it on: a test knob that adjusts the plan's own
    // descriptors, from the environment or config only, never game memory. False refuses the plan, and the hook logs why.
    // A knob that lowers an extension's cap names itself in the extension's note.
    bool (*prepare)() = nullptr;
};

struct Layout {
    bool ok = false;
    char error[ERROR_SIZE] = {};
    uint32_t size = 0;
    std::array<uint32_t, MAX_MOVES> offset = {};
    std::array<ExtLayout, MAX_EXTENSIONS> ext = {};
};

enum class After : uint8_t {
    ok,
    not_listed,
    not_applied,
};

// Whether plans[i] may apply: its `after` names a plan listed before it whose applied[j] is true. applied holds at least
// i entries.
inline After after_state(std::span<const Plan *const> plans, size_t i, std::span<const bool> applied)
{
    const char *after = plans[i] ? plans[i]->after : nullptr;
    if (!after)
        return After::ok;
    for (size_t j = 0; j < i && j < applied.size(); j++)
        if (plans[j] && plans[j]->name && std::strcmp(plans[j]->name, after) == 0)
            return applied[j] ? After::ok : After::not_applied;
    return After::not_listed;
}

inline uint32_t align16(uint32_t v) { return (v + 15u) & ~15u; }

inline Layout layout(const Plan &p)
{
    Layout l;
    const Owner &o = p.owner;
    if ((p.moves.empty() && p.extensions.empty()) || p.moves.size() > MAX_MOVES || p.extensions.size() > MAX_EXTENSIONS) {
        std::snprintf(l.error, sizeof l.error, "%zu moves and %zu extensions (1 to %zu moves, up to %zu extensions)",
                      p.moves.size(), p.extensions.size(), MAX_MOVES, MAX_EXTENSIONS);
        return l;
    }
    if (!p.extensions.empty() && o.kind != OwnerKind::heap) {
        std::snprintf(l.error, sizeof l.error, "an extension needs a heap owner");
        return l;
    }
    if (!o.binding || !o.size) {
        std::snprintf(l.error, sizeof l.error, "the owner has no binding or size");
        return l;
    }
    for (size_t i = 0; i < p.moves.size(); i++) {
        const Move &m = p.moves[i];
        if (m.to <= m.from || m.to > o.size || m.size < m.to - m.from) {
            std::snprintf(l.error, sizeof l.error, "move %zu [0x%x, 0x%x) to 0x%x bytes does not fit an owner of 0x%x", i, m.from,
                          m.to, m.size, o.size);
            return l;
        }
        for (size_t j = 0; j < i; j++)
            if (m.from < p.moves[j].to && p.moves[j].from < m.to) {
                std::snprintf(l.error, sizeof l.error, "moves %zu and %zu overlap", j, i);
                return l;
            }
        for (const Extension &x : p.extensions) {
            bool table = m.from < stock_end(x) && x.base < m.to;
            bool count = has_count(x) && m.from < uint64_t(x.count) + 8 && x.count < m.to;
            if (table || count) {
                std::snprintf(l.error, sizeof l.error, "move %zu covers extension %s's %s", i, x.name ? x.name : "?",
                              table ? "stock table" : "count");
                return l;
            }
        }
    }
    uint64_t cursor = o.kind == OwnerKind::heap ? align16(o.size > o.keep ? o.size : o.keep) : 0;
    for (size_t i = 0; i < p.moves.size(); i++) {
        const Move &m = p.moves[i];
        uint64_t at = cursor + ((uint64_t(m.from) - cursor) & 15);
        l.offset[i] = uint32_t(at);
        cursor = at + m.size;
    }
    for (size_t i = 0; i < p.extensions.size(); i++)
        if (!extension_place(p.extensions[i], o.size, cursor, l.ext[i], l.error, sizeof l.error))
            return l;
    uint64_t need = cursor;
    for (size_t i = 0; i < p.extensions.size(); i++) {
        bool stepped = false;
        for (const Accessor &a : p.accessors)
            stepped = stepped || (a.field == Field::ext_step && a.old_value == int64_t(p.extensions[i].stride));
        if (stepped)
            tag_place(p.extensions[i], cursor, l.ext[i], need);
    }
    cursor = cursor > need ? cursor : need;
    if (cursor > 0x7fff0000ull) {
        std::snprintf(l.error, sizeof l.error, "the grown owner needs 0x%llx bytes", (unsigned long long)cursor);
        return l;
    }
    l.size = align16(uint32_t(cursor));
    l.ok = true;
    return l;
}

// The extension a site names: the one whose count (ext_count) or stride (ext_index, ext_step) is `old`, or whose stock
// table holds the offset (ext_scaled, ext_end); -1 for none, -2 when two match.
inline int extension_of(const Plan &p, Field f, int64_t old)
{
    int found = -1;
    for (size_t i = 0; i < p.extensions.size(); i++) {
        const Extension &x = p.extensions[i];
        bool match = false;
        switch (f) {
        case Field::ext_count:
            match = has_count(x) && old == int64_t(x.count);
            break;
        case Field::ext_index:
        case Field::ext_step:
            match = old == int64_t(x.stride);
            break;
        case Field::ext_scaled:
        case Field::ext_end:
            match = old >= int64_t(x.base) && old < int64_t(stock_end(x));
            break;
        default:
            break;
        }
        if (match) {
            if (found >= 0)
                return -2;
            found = int(i);
        }
    }
    return found;
}

inline int move_of(const Plan &p, int64_t offset)
{
    for (size_t i = 0; i < p.moves.size(); i++)
        if (offset >= int64_t(p.moves[i].from) && offset < int64_t(p.moves[i].to))
            return int(i);
    return -1;
}

inline int64_t moved(const Plan &p, const Layout &l, int64_t offset)
{
    int i = move_of(p, offset);
    return i < 0 ? offset : int64_t(l.offset[size_t(i)]) + (offset - int64_t(p.moves[size_t(i)].from));
}

struct Decoded {
    uint8_t length = 0;
    bool rip_relative = false;
    uint8_t disp_size = 0;
    uint8_t disp_offset = 0;
    int64_t disp = 0;
    uint8_t imm_size = 0;
    uint8_t imm_offset = 0;
    bool imm_relative = false;
    uint64_t imm = 0;
    uint16_t operand_width = 0;
};

struct Where {
    uint64_t site = 0;
    uint64_t image_base = 0;
    uint64_t owner = 0;
    uint64_t block = 0;
};

struct Patch {
    bool ok = false;
    bool hooked = false;
    char error[ERROR_SIZE] = {};
    uint8_t offset = 0;
    uint8_t size = 0;
    uint64_t bytes = 0;
    int64_t from = 0;
    int64_t to = 0;
};

inline int64_t sign_extend(uint64_t v, unsigned bits)
{
    if (bits >= 64)
        return int64_t(v);
    uint64_t m = uint64_t(1) << (bits - 1);
    v &= (uint64_t(1) << bits) - 1;
    return int64_t((v ^ m) - m);
}

inline bool fits_signed(int64_t v, unsigned bits)
{
    int64_t lo = -(int64_t(1) << (bits - 1)), hi = (int64_t(1) << (bits - 1)) - 1;
    return v >= lo && v <= hi;
}

inline Patch fail(Patch p, const char *what)
{
    std::snprintf(p.error, sizeof p.error, "%s", what);
    return p;
}

inline Patch patch(const Plan &p, const Layout &l, const Accessor &a, const Decoded &d, const Where &w)
{
    Patch out;
    char text[ERROR_SIZE];
    if (!d.length)
        return fail(out, "does not decode");
    bool image = p.owner.kind == OwnerKind::image;
    switch (a.field) {
    case Field::disp8:
    case Field::disp: {
        bool hooked = a.field == Field::disp8;
        if (hooked && image)
            return fail(out, "is hooked, and an image owner is live: a hooked accessor needs a heap owner not made yet");
        if (d.rip_relative || !d.disp_size)
            return fail(out, d.rip_relative ? "is rip-relative: list it as rip" : "has no displacement");
        if (d.disp_size != 4 && !hooked)
            return fail(out, "has a disp8: list it as disp8");
        if (d.disp_size == 4 && hooked)
            return fail(out, "has a disp32: list it as disp");
        if (d.disp != a.old_value) {
            std::snprintf(text, sizeof text, "displacement 0x%llx, the plan says 0x%llx", (unsigned long long)d.disp,
                          (unsigned long long)a.old_value);
            return fail(out, text);
        }
        int64_t next = a.value;
        if (next == DERIVE) {
            int64_t offset = image ? int64_t(w.image_base) + d.disp - int64_t(w.owner) : d.disp;
            if (move_of(p, offset) < 0) {
                std::snprintf(text, sizeof text, "displacement 0x%llx is in no move", (unsigned long long)d.disp);
                return fail(out, text);
            }
            next = moved(p, l, offset);
            if (image)
                next = int64_t(w.block) + next - int64_t(w.image_base);
        }
        if (!fits_signed(next, 32))
            return fail(out, "the new displacement does not fit 32 bits");
        out.hooked = hooked;
        out.offset = hooked ? 0 : d.disp_offset;
        out.size = hooked ? 0 : 4;
        out.bytes = hooked ? 0 : uint64_t(next) & 0xffffffffull;
        out.from = d.disp;
        out.to = next;
        out.ok = true;
        return out;
    }
    case Field::rip: {
        if (!d.rip_relative || d.disp_size != 4)
            return fail(out, "is not rip-relative");
        if (!image)
            return fail(out, "a rip-relative accessor needs an image owner");
        int64_t target = int64_t(w.site) + d.length + d.disp;
        int64_t offset = target - int64_t(w.owner);
        if (offset != a.old_value) {
            std::snprintf(text, sizeof text, "addresses owner+0x%llx, the plan says +0x%llx", (unsigned long long)offset,
                          (unsigned long long)a.old_value);
            return fail(out, text);
        }
        int64_t next_target = a.value;
        if (next_target == DERIVE) {
            if (move_of(p, offset) < 0)
                return fail(out, "addresses no move");
            next_target = int64_t(w.block) + moved(p, l, offset);
        } else {
            next_target = int64_t(w.owner) + next_target;
        }
        int64_t next = next_target - (int64_t(w.site) + d.length);
        if (!fits_signed(next, 32))
            return fail(out, "the new target is out of rip-relative reach");
        out.offset = d.disp_offset;
        out.size = 4;
        out.bytes = uint64_t(next) & 0xffffffffull;
        out.from = target;
        out.to = next_target;
        out.ok = true;
        return out;
    }
    case Field::ext_count: {
        int x = extension_of(p, a.field, a.old_value);
        if (x < 0)
            return fail(out, x == -2 ? "names two extensions' counts" : "names no extension's count");
        if (image)
            return fail(out, "an extension needs a heap owner");
        if (d.rip_relative || !d.disp_size)
            return fail(out, d.rip_relative ? "is rip-relative" : "has no displacement");
        if (d.disp != a.old_value) {
            std::snprintf(text, sizeof text, "displacement 0x%llx, the plan says 0x%llx", (unsigned long long)d.disp,
                          (unsigned long long)a.old_value);
            return fail(out, text);
        }
        bool hooked = d.disp_size != 4;
        int64_t next = l.ext[size_t(x)].header;
        out.hooked = hooked;
        out.offset = hooked ? 0 : d.disp_offset;
        out.size = hooked ? 0 : 4;
        out.bytes = hooked ? 0 : uint64_t(next) & 0xffffffffull;
        out.from = d.disp;
        out.to = next;
        out.ok = true;
        return out;
    }
    case Field::ext_index:
    case Field::ext_scaled:
    case Field::ext_step: {
        int x = extension_of(p, a.field, a.old_value);
        if (x < 0)
            return fail(out, x == -2 ? "names two extensions" : "names no extension of the plan");
        if (image)
            return fail(out, "an extension needs a heap owner");
        if (d.rip_relative)
            return fail(out, "is rip-relative");
        int64_t disp = a.field == Field::ext_scaled && a.value != DERIVE ? a.value : a.old_value;
        if (a.field == Field::ext_scaled && d.disp != disp) {
            std::snprintf(text, sizeof text, "displacement 0x%llx, the plan says 0x%llx", (unsigned long long)d.disp,
                          (unsigned long long)disp);
            return fail(out, text);
        }
        if (a.field != Field::ext_scaled && (!d.imm_size || int64_t(d.imm) != a.old_value) &&
            !(a.field == Field::ext_step && d.disp == a.old_value)) {
            std::snprintf(text, sizeof text, "does not step or multiply by the plan's 0x%llx", (unsigned long long)a.old_value);
            return fail(out, text);
        }
        if (a.field == Field::ext_step && (!l.ext[size_t(x)].tag || !fits_signed(l.ext[size_t(x)].tag_delta, 32)))
            return fail(out, "its extension has no step tag within 2 GB");
        out.hooked = true;
        out.from = a.old_value;
        out.to = l.ext[size_t(x)].gap;
        out.ok = true;
        return out;
    }
    case Field::ext_end:
        return fail(out, "is an ext_end, which ext_scaled (lea) or ext_index (imul) covers");
    case Field::imm_wide:
    case Field::imm: {
        bool hooked = a.field == Field::imm_wide;
        if (hooked && image)
            return fail(out, "is hooked, and an image owner is live: a hooked accessor needs a heap owner not made yet");
        if (!d.imm_size || d.imm_relative)
            return fail(out, d.imm_relative ? "has a relative immediate" : "has no immediate");
        if (d.imm_size > 4)
            return fail(out, "has a 64-bit immediate");
        unsigned bits = d.imm_size * 8u;
        bool full = d.operand_width == bits;
        int64_t as_signed = sign_extend(d.imm, bits);
        int64_t as_unsigned = int64_t(d.imm & ((uint64_t(1) << bits) - 1));
        if (a.old_value != as_signed && !(full && a.old_value == as_unsigned)) {
            std::snprintf(text, sizeof text, "immediate 0x%llx, the plan says 0x%llx", (unsigned long long)as_unsigned,
                          (unsigned long long)a.old_value);
            return fail(out, text);
        }
        int64_t next = a.value;
        if (next == DERIVE) {
            if (image || a.old_value != int64_t(p.owner.size))
                return fail(out, "an immediate other than the owner's size needs its new value");
            next = l.size;
        }
        bool fits = full ? next >= -(int64_t(1) << (bits - 1)) && next < (int64_t(1) << bits) : fits_signed(next, bits);
        if (hooked) {
            if (fits)
                return fail(out, "the new immediate fits in place: list it as imm");
            if (!fits_signed(next, 32))
                return fail(out, "the new immediate does not fit 32 bits");
            out.hooked = true;
            out.from = a.old_value;
            out.to = next;
            out.ok = true;
            return out;
        }
        if (!fits) {
            std::snprintf(text, sizeof text, "the new immediate 0x%llx does not fit %u bits", (unsigned long long)next, bits);
            return fail(out, text);
        }
        out.offset = d.imm_offset;
        out.size = d.imm_size;
        out.bytes = uint64_t(next) & ((uint64_t(1) << bits) - 1);
        out.from = a.old_value;
        out.to = next;
        out.ok = true;
        return out;
    }
    }
    return fail(out, "has an unknown field");
}

// How a plan's writes went: done, or the stage and the accessor that failed, after everything before it was undone
// (restored false when an undo failed too, which leaves the game half patched).
struct Committed {
    enum class Stage : uint8_t { done, freeze, write, enable, finish } stage = Stage::done;
    size_t at = 0;
    bool restored = true;
    explicit operator bool() const { return stage == Stage::done; }
};

// Writes a plan, all or nothing. Frozen: every in-place accessor in order (Ops::write keeps the bytes it replaces);
// thawed: every hooked accessor's hook enabled, each enable trapping the threads itself. A failed write puts the
// writes before it back while still frozen; a failed enable disables the hooks enabled before it, then freezes again
// and puts every in-place write back. Last, thawed, the plan's finish step; when it fails every hook is disabled and
// every in-place write put back, frozen. Ops: freeze() -> bool (true once every other thread is held), thaw(),
// write(i) -> bool, restore(i) -> bool, enable(i) -> bool, disable(i), finish() -> bool; hooked[i] is accessor i's kind.
template <class Ops> inline Committed commit(Ops &ops, std::span<const bool> hooked)
{
    Committed c;
    size_t n = hooked.size();
    auto undo_writes = [&](size_t upto) {
        bool ok = true;
        for (size_t i = upto; i-- > 0;)
            if (!hooked[i])
                ok = ops.restore(i) && ok;
        return ok;
    };
    if (!ops.freeze()) {
        ops.thaw();
        c.stage = Committed::Stage::freeze;
        return c;
    }
    for (size_t i = 0; i < n; i++)
        if (!hooked[i] && !ops.write(i)) {
            c.stage = Committed::Stage::write;
            c.at = i;
            c.restored = undo_writes(i);
            ops.thaw();
            return c;
        }
    ops.thaw();
    for (size_t i = 0; i < n; i++) {
        if (!hooked[i] || ops.enable(i))
            continue;
        c.stage = Committed::Stage::enable;
        c.at = i;
        for (size_t j = i; j-- > 0;)
            if (hooked[j])
                ops.disable(j);
        c.restored = ops.freeze() && undo_writes(n);
        ops.thaw();
        return c;
    }
    if (ops.finish())
        return c;
    c.stage = Committed::Stage::finish;
    c.at = n;
    for (size_t j = n; j-- > 0;)
        if (hooked[j])
            ops.disable(j);
    c.restored = ops.freeze() && undo_writes(n);
    ops.thaw();
    return c;
}

}
