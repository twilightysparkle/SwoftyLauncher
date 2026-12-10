#include "core/capacity/rip_scan.hpp"

#include "core/capacity/rip_scan_logic.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/loader/image.hpp"
#include "core/runtime/loader/scanner.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <string>
#include <vector>

// The scans of the relocation plans (rip_scan_logic.hpp holds the rule): one pass over the game's code section for the
// targets of every plan, then a Zydis decode of each candidate, then each scan's count against the one its plan lists
// for this build. A plan whose scans do not all hold is refused by relocate.cpp, which writes nothing for it.

namespace {

namespace cap = swofty_core::capacity;
namespace rs = swofty_core::capacity::rip_scan;

constexpr size_t MAX_SCANNING = 8;
constexpr size_t MAX_SCANS = 8;
constexpr size_t SITE_SIZE = 64;

struct Result {
    const cap::Plan *plan = nullptr;
    bool ok = false;
    char why[cap::ERROR_SIZE] = {};
    char sites[MAX_SCANS][SITE_SIZE] = {};
    std::vector<cap::ScanHit> hits;
};

constinit Result *results[MAX_SCANNING] = {};
constinit size_t result_count = 0;

[[gnu::format(printf, 2, 3)]] void fail(Result *r, const char *format, ...)
{
    if (!r->ok)
        return;
    r->ok = false;
    va_list args;
    va_start(args, format);
    std::vsnprintf(r->why, sizeof r->why, format, args);
    va_end(args);
}

const Result *result_of(const cap::Plan &p)
{
    for (size_t i = 0; i < result_count; i++)
        if (results[i]->plan == &p)
            return results[i];
    return nullptr;
}

}

namespace swofty_core::capacity {

void run_scans(std::span<const Plan *const> plans, std::span<const bool> wanted)
{
    struct Owner {
        Result *result;
        uint32_t scan;
    };
    std::vector<uint64_t> targets;
    std::vector<Owner> owners;
    for (size_t k = 0; k < plans.size(); k++) {
        const Plan *p = plans[k];
        if (!p || p->scans.empty() || k >= wanted.size() || !wanted[k])
            continue;
        if (result_count == MAX_SCANNING) {
            swofty::log("[cap] scans: more scanning plans than the core keeps; %s and the plans after it are not scanned",
                        p->name);
            break;
        }
        Result *r = new Result;
        r->plan = p;
        r->ok = true;
        results[result_count++] = r;
        for (size_t i = 0; i < p->scans.size() && i < MAX_SCANS; i++)
            std::snprintf(r->sites[i], SITE_SIZE, "%s.scan+0x%x", p->name, p->scans[i].offset);
        if (p->scans.size() > MAX_SCANS) {
            fail(r, "%zu scans (at most %zu)", p->scans.size(), MAX_SCANS);
            continue;
        }
        if (p->owner.kind != OwnerKind::image) {
            fail(r, "a scan needs an image owner");
            continue;
        }
        uint64_t owner = swofty::api->resolve(p->owner.binding);
        if (!owner) {
            fail(r, "scan: %s does not resolve", p->owner.binding);
            continue;
        }
        for (size_t i = 0; i < p->scans.size(); i++) {
            targets.push_back(owner + p->scans[i].offset);
            owners.push_back({r, uint32_t(i)});
        }
    }
    if (targets.empty())
        return;
    runtime::loader::GameImage &img = runtime::loader::image();
    std::string name = runtime::loader::scanner().game_code();
    const IMAGE_SECTION_HEADER *s = img.section_by_name(name);
    uint64_t lo = s ? img.base() + s->VirtualAddress : 0, hi = s ? img.section_end(s) : 0;
    uint64_t readable = 0;
    if (s)
        runtime::loader::each_committed(lo, hi, [&](uintptr_t, size_t n) { readable += n; });
    if (!s || readable != hi - lo) {
        for (const Owner &o : owners)
            fail(o.result, "scan: the code section %s %s", name.c_str(), s ? "is not readable throughout" : "is missing");
        swofty::log("[cap] scans: not run: the code section %s %s", name.c_str(),
                    s ? "is not readable throughout" : "is missing");
        return;
    }
    LARGE_INTEGER t0, t1, hz;
    QueryPerformanceCounter(&t0);
    std::vector<std::pair<uint64_t, size_t>> candidates;
    rs::raw_pass(reinterpret_cast<const uint8_t *>(lo), size_t(hi - lo), lo, targets,
                 [&](size_t offset, size_t target) { candidates.push_back({lo + offset, target}); });
    std::vector<uint32_t> counts(targets.size());
    rs::Walk walk;
    size_t hits = 0;
    for (const auto &[disp_at, t] : candidates) {
        rs::Confirmed c = rs::confirm(disp_at, targets[t], img.function_base_of(disp_at), walk,
                                      [](uint64_t at, Decoded &d) { return decode(at, d); });
        Result *r = owners[t].result;
        if (c.verdict == rs::Verdict::hit) {
            r->hits.push_back({c.insn, owners[t].scan});
            counts[t]++;
            hits++;
        } else if (c.verdict == rs::Verdict::unconfirmed) {
            unsigned long long at = disp_at;
            fail(r, "scan+0x%x: the displacement at 0x%llx does not decode to one instruction",
                 r->plan->scans[owners[t].scan].offset, at);
        }
    }
    QueryPerformanceCounter(&t1);
    QueryPerformanceFrequency(&hz);
    runtime::build_proof::Build b = runtime::running_build();
    for (size_t t = 0; t < targets.size(); t++) {
        Result *r = owners[t].result;
        const Scan &scan = r->plan->scans[owners[t].scan];
        int64_t want = rs::expected(scan, b);
        if (want < 0)
            fail(r, "scan+0x%x: the plan lists no count for %s", scan.offset,
                 runtime::build_proof::exe_name(b, runtime::running_exe()).c_str());
        else if (counts[t] != want)
            fail(r, "scan+0x%x: %u instructions on this build, the plan expects %lld", scan.offset, counts[t], (long long)want);
    }
    double ms = double(t1.QuadPart - t0.QuadPart) * 1000.0 / double(hz.QuadPart);
    unsigned long long bytes = hi - lo;
    swofty::log("[cap] scans: %zu hits in %.1f ms (%zu candidates toward %zu targets in %s, 0x%llx bytes)", hits, ms,
                candidates.size(), targets.size(), name.c_str(), bytes);
}

const std::vector<ScanHit> *scan_hits(const Plan &p, const char **why)
{
    const Result *r = result_of(p);
    if (!r || !r->ok) {
        *why = r ? r->why : "its scans did not run";
        return nullptr;
    }
    return &r->hits;
}

const char *scan_site(const Plan &p, uint32_t scan)
{
    const Result *r = result_of(p);
    return r && scan < MAX_SCANS ? r->sites[scan] : "scan";
}

}
