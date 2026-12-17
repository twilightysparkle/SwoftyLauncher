#include "sites.hpp"

#include <cstdio>
#include <cstring>

#include "pattern_scan.h"

namespace f1m {

namespace {

const Section *section_of(const std::vector<Section> &sections, uintptr_t at, size_t n)
{
    for (const auto &s : sections) {
        auto lo = reinterpret_cast<uintptr_t>(s.start);
        if (at >= lo && at - lo <= s.size && s.size - (at - lo) >= n)
            return &s;
    }
    return nullptr;
}

std::string hex(uintptr_t v)
{
    char buf[24];
    std::snprintf(buf, sizeof buf, "0x%llx", static_cast<unsigned long long>(v));
    return buf;
}

int32_t disp32(uintptr_t at)
{
    int32_t d;
    std::memcpy(&d, reinterpret_cast<const void *>(at), 4);
    return d;
}

// Resolves a row that matched once at `match`: its site and target, or why not.
void resolve_one(const SwoftyF1mSiteRow &row, uintptr_t match, const std::vector<Section> &sections, RowResult &res)
{
    res.match = match;
    switch (row.resolve) {
    case SWOFTY_F1M_RESOLVE_ADDR:
        res.site = res.address = match + static_cast<uintptr_t>(row.anchor);
        break;
    case SWOFTY_F1M_RESOLVE_RIPREL: {
        res.site = match + static_cast<uintptr_t>(row.insn);
        uintptr_t end = res.site + static_cast<uintptr_t>(row.len);
        if (row.len < 5 || !section_of(sections, res.site, static_cast<size_t>(row.len))) {
            res.why = "its rip-relative instruction does not fit in the image";
            return;
        }
        res.address = end + static_cast<uintptr_t>(static_cast<intptr_t>(disp32(end - 4)));
        break;
    }
    case SWOFTY_F1M_RESOLVE_REL32: {
        res.site = match + static_cast<uintptr_t>(row.insn);
        if (!section_of(sections, res.site, 5)) {
            res.why = "its call does not fit in the image";
            return;
        }
        uint8_t op = *reinterpret_cast<const uint8_t *>(res.site);
        if (op != 0xE8 && op != 0xE9) {
            res.why = "the instruction at its site is not a call or jmp";
            return;
        }
        res.address = res.site + 5 + static_cast<uintptr_t>(static_cast<intptr_t>(disp32(res.site + 1)));
        break;
    }
    default:
        res.why = "unknown resolve kind " + std::to_string(row.resolve);
        return;
    }
    if (!section_of(sections, res.address, 1)) {
        res.why = "its target " + hex(res.address) + " is outside the exe's image";
        res.address = 0;
        return;
    }
    if (row.expect) {
        int want[64];
        int n = parse_pattern(row.expect, want, 64);
        if (n <= 0) {
            res.why = "its expected bytes do not parse";
            res.address = 0;
            return;
        }
        if (!section_of(sections, res.address, static_cast<size_t>(n))) {
            res.why = "its expected bytes run past the image";
            res.address = 0;
            return;
        }
        auto *at = reinterpret_cast<const uint8_t *>(res.address);
        for (int i = 0; i < n; i++)
            if (want[i] >= 0 && at[i] != want[i]) {
                res.why = "the bytes at its target are not the ones it expects";
                res.address = 0;
                return;
            }
    }
    res.thunk = row.thunk != 0;
}

} // namespace

const SwoftyF1mKnownBuild *known_build(std::string_view sha256)
{
    if (sha256.size() != 64)
        return nullptr;
    for (const auto &b : SWOFTY_F1M_KNOWN_BUILDS) {
        bool same = true;
        for (size_t i = 0; i < 64 && same; i++) {
            char c = sha256[i];
            if (c >= 'A' && c <= 'F')
                c = static_cast<char>(c - 'A' + 'a');
            same = c == b.sha256[i];
        }
        if (same)
            return &b;
    }
    return nullptr;
}

const SwoftyF1mKnownBuild *twin_build(uint32_t image_size, uint32_t pe_timestamp)
{
    for (const auto &b : SWOFTY_F1M_KNOWN_BUILDS)
        if (b.image_size && b.image_size == image_size && b.pe_timestamp == pe_timestamp)
            return &b;
    return nullptr;
}

std::string known_build_names()
{
    std::string out;
    for (const auto &b : SWOFTY_F1M_KNOWN_BUILDS)
        out += (out.empty() ? "" : ", ") + std::string(b.name);
    return out;
}

std::vector<RowResult> resolve_rows(const SwoftyF1mSiteRow *rows, size_t count, const std::vector<Section> &sections)
{
    std::vector<RowResult> out(count);
    std::vector<std::vector<int>> pats(count);
    std::vector<int> hits(count, 0);
    std::vector<uintptr_t> first(count, 0);
    std::vector<bool> searched(count, false);
    std::vector<ScanPattern> scan;
    for (size_t r = 0; r < count; r++) {
        out[r].id = rows[r].id;
        if (!rows[r].pattern) {
            out[r].why = "not found yet (no signature for this build)";
            continue;
        }
        pats[r].resize(512);
        int n = parse_pattern(rows[r].pattern, pats[r].data(), 512);
        int a1, a2;
        if (n <= 0 || !pick_anchors(pats[r].data(), n, &a1, &a2)) {
            out[r].why = "its signature does not parse";
            pats[r].clear();
            continue;
        }
        pats[r].resize(static_cast<size_t>(n));
    }
    for (const auto &s : sections) {
        std::vector<size_t> which;
        scan.clear();
        for (size_t r = 0; r < count; r++) {
            if (pats[r].empty() || (rows[r].section && s.name != rows[r].section))
                continue;
            searched[r] = true;
            ScanPattern p{};
            p.pat = pats[r].data();
            p.n = static_cast<int>(pats[r].size());
            pick_anchors(p.pat, p.n, &p.a1, &p.a2);
            scan.push_back(p);
            which.push_back(r);
        }
        if (scan.empty())
            continue;
        std::vector<int> h(scan.size(), 0);
        std::vector<uintptr_t> f(scan.size(), 0);
        MultiScan ms;
        if (!multi_prepare(&ms, scan.data(), static_cast<int>(scan.size()))) {
            for (size_t j = 0; j < scan.size(); j++)
                h[j] = scan_range(s.start, s.start + s.size, scan[j].pat, scan[j].n, scan[j].a1, scan[j].a2, &f[j]);
        } else {
            multi_scan_range(&ms, s.start, s.start + s.size, h.data(), f.data());
            multi_free(&ms);
        }
        for (size_t j = 0; j < scan.size(); j++) {
            size_t r = which[j];
            if (h[j] && !hits[r])
                first[r] = f[j];
            hits[r] += h[j];
        }
    }
    for (size_t r = 0; r < count; r++) {
        if (pats[r].empty())
            continue;
        if (!searched[r])
            out[r].why = std::string("the exe has no ") + (rows[r].section ? rows[r].section : "section") + " section";
        else if (!hits[r])
            out[r].why = ROW_NO_MATCH;
        else if (hits[r] > 1)
            out[r].why = std::to_string(hits[r]) + " matches on this build (needs exactly one)";
        else
            resolve_one(rows[r], first[r], sections, out[r]);
    }
    return out;
}

std::vector<RowResult> resolve_rows(const SwoftyF1mKnownBuild &build, const std::vector<Section> &sections,
                                    const std::set<std::string> *only)
{
    const size_t count = site_row_count();
    std::vector<SwoftyF1mSiteRow> rows(SWOFTY_F1M_SITE_ROWS, SWOFTY_F1M_SITE_ROWS + count);
    std::vector<unsigned> targets(count, 0);
    std::vector<std::string> known_miss(count);
    for (size_t r = 0; r < count; r++) {
        for (int i = 0; i < build.override_count; i++)
            if (!std::strcmp(rows[r].id, build.overrides[i].row.id)) {
                rows[r] = build.overrides[i].row;
                targets[r] = build.overrides[i].target_rva;
            }
        // An override names its section as the analysed build does, like every row, so it is mapped too.
        for (int i = 0; i < build.section_count; i++)
            if (rows[r].section && !std::strcmp(rows[r].section, build.sections[i].from)) {
                rows[r].section = build.sections[i].to;
                break;
            }
        for (int i = 0; i < build.miss_count; i++)
            if (!std::strcmp(rows[r].id, build.misses[i].row)) {
                rows[r].pattern = nullptr;
                known_miss[r] = std::string("does not resolve on this build: ") + build.misses[i].why;
            }
        if (only && !only->count(rows[r].id) && !targets[r])
            rows[r].pattern = nullptr;
    }
    auto out = resolve_rows(rows.data(), count, sections);
    uintptr_t image = 0;
    for (const auto &s : sections)
        if (!image && s.rva)
            image = reinterpret_cast<uintptr_t>(s.start) - s.rva;
    for (size_t r = 0; r < count; r++) {
        if (!known_miss[r].empty()) {
            out[r].why = known_miss[r];
        } else if (targets[r]) {
            out[r].why.clear();
            auto *at = image ? section_of(sections, image + targets[r], 1) : nullptr;
            if (!at) {
                out[r].why = "its target is outside the exe's image";
                continue;
            }
            out[r].match = out[r].site = out[r].address = image + targets[r];
            int want[64];
            int n = rows[r].expect ? parse_pattern(rows[r].expect, want, 64) : 0;
            if (n <= 0 || !section_of(sections, out[r].address, static_cast<size_t>(n))) {
                out[r].why = "the bytes it expects at its target are missing or run past the image";
                out[r].address = 0;
                continue;
            }
            auto *p = reinterpret_cast<const uint8_t *>(out[r].address);
            for (int i = 0; i < n; i++)
                if (want[i] >= 0 && p[i] != want[i]) {
                    out[r].why = "the bytes at its target are not the ones it expects";
                    out[r].address = 0;
                    break;
                }
            out[r].thunk = rows[r].thunk != 0;
        }
    }
    return out;
}

size_t site_row_count() { return sizeof SWOFTY_F1M_SITE_ROWS / sizeof *SWOFTY_F1M_SITE_ROWS; }

} // namespace f1m
