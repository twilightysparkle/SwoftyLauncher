// Host-native unit test for the scanned accessors and the vehicle table plan (native/src/core/capacity/rip_scan_logic.hpp,
// vehicle_table_logic.hpp). Built and run by native/test/run_tests.sh rip_scan with re/db/relocations/vehicle_table.tsv,
// whose scan rows must hold the counts the plan lists per build.
//
// The code bytes stand for KB instructions: movzx ecx, byte [rip+count] (0x140173d80), cmp byte [rip+count], 0
// (0x14020886a), lea rcx, [rip+table] (0x14462964d) and the leaf lea rdx, [rip+table] at 0x140a0162c, which no .pdata
// function holds and which also decodes from its second byte to the same end.

#include "core/capacity/rip_scan_logic.hpp"
#include "core/capacity/vehicle_table_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <map>
#include <sstream>
#include <string>
#include <vector>

namespace cap = swofty_core::capacity;
namespace rs = swofty_core::capacity::rip_scan;
namespace vt = swofty_core::capacity::vehicle_table;
using runtime::build_proof::Build;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

constexpr uint64_t VA = 0x140001000;
constexpr uint64_t COUNT = 0x140005000, TABLE = COUNT + 4;

struct Code {
    std::vector<uint8_t> bytes = std::vector<uint8_t>(0x200, 0xcc);
    std::map<uint64_t, cap::Decoded> insns;

    void rip(uint64_t at, std::vector<uint8_t> opcode, uint64_t target, uint8_t immediate)
    {
        uint8_t length = uint8_t(opcode.size() + 4 + immediate);
        int32_t disp = int32_t(int64_t(target) - int64_t(at + length));
        size_t o = size_t(at - VA);
        std::memcpy(&bytes[o], opcode.data(), opcode.size());
        std::memcpy(&bytes[o + opcode.size()], &disp, 4);
        cap::Decoded d;
        d.length = length;
        d.rip_relative = true;
        d.disp_size = 4;
        d.disp_offset = uint8_t(opcode.size());
        d.disp = disp;
        insns[at] = d;
    }

    void plain(uint64_t at, std::vector<uint8_t> raw)
    {
        std::memcpy(&bytes[size_t(at - VA)], raw.data(), raw.size());
        cap::Decoded d;
        d.length = uint8_t(raw.size());
        insns[at] = d;
    }

    bool decode(uint64_t at, cap::Decoded &d) const
    {
        auto it = insns.find(at);
        if (it == insns.end())
            return false;
        d = it->second;
        return true;
    }
};

static std::vector<std::string> split(const std::string &line)
{
    std::vector<std::string> out;
    std::stringstream s(line);
    std::string cell;
    while (std::getline(s, cell, '\t'))
        out.push_back(cell);
    return out;
}

static void scan_rule()
{
    Code c;
    const uint64_t f = VA + 0x10;
    c.plain(f, {0x53});
    c.rip(f + 1, {0x0f, 0xb6, 0x0d}, COUNT, 0);
    c.rip(f + 8, {0x80, 0x3d}, COUNT, 1);
    c.plain(f + 15, {0x48, 0xb8, 0x05, 0, 0, 0, 0, 0, 0, 0});
    int32_t fake = int32_t(int64_t(TABLE) - int64_t(f + 15 + 3 + 4));
    std::memcpy(&c.bytes[size_t(f + 15 + 3 - VA)], &fake, 4);
    c.rip(f + 25, {0x48, 0x8d, 0x0d}, TABLE, 0);
    c.plain(f + 32, {0xc3});
    const uint64_t leaf = VA + 0x100;
    c.rip(leaf, {0x48, 0x8d, 0x15}, TABLE, 0);
    cap::Decoded shorter = c.insns[leaf];
    shorter.length--;
    shorter.disp_offset--;
    c.insns[leaf + 1] = shorter;
    c.plain(leaf + 7, {0xc3});
    const uint64_t odd = VA + 0x180;
    c.rip(odd, {0x0f, 0xb6, 0x05}, TABLE, 0);
    cap::Decoded other = c.insns[odd];
    other.length++;
    c.insns[odd + 1] = other;
    c.insns[odd + 1].disp_offset = 2;

    auto function_start = [&](uint64_t at) -> uint64_t { return at >= f && at < f + 33 ? f : 0; };
    auto dec = [&](uint64_t at, cap::Decoded &d) { return c.decode(at, d); };
    const uint64_t targets[] = {COUNT, TABLE};
    std::vector<std::pair<uint64_t, size_t>> candidates;
    rs::raw_pass(c.bytes.data(), c.bytes.size(), VA, targets, [&](size_t o, size_t t) { candidates.push_back({VA + o, t}); });
    expect(candidates.size() == 7,
           "the raw pass finds 7 candidates: the movzx in both windows (the table's starts at the count), one each else");

    rs::Walk w;
    std::vector<uint64_t> hits[2];
    int unconfirmed = 0;
    for (auto [at, t] : candidates) {
        rs::Confirmed r = rs::confirm(at, targets[t], function_start(at), w, dec);
        if (r.verdict == rs::Verdict::hit)
            hits[t].push_back(r.insn);
        unconfirmed += r.verdict == rs::Verdict::unconfirmed;
    }
    expect(hits[0].size() == 2 && hits[0][0] == f + 1 && hits[0][1] == f + 8,
           "movzx and cmp byte [rip+count], 0 (an immediate after the displacement) reach the count");
    expect(hits[1].size() == 2 && hits[1][0] == f + 25 && hits[1][1] == leaf,
           "the lea in the function and the leaf lea reach the table; the movabs immediate does not");
    expect(unconfirmed == 1, "a displacement whose backward decodes end at different bytes is unconfirmed");

    rs::Walk fresh;
    rs::Confirmed r = rs::confirm(leaf + 3, TABLE, 0, fresh, dec);
    expect(r.verdict == rs::Verdict::hit && r.insn == leaf, "the leaf hit is its longest decode, prefixes included");
    r = rs::confirm(f + 18, TABLE, f, fresh, dec);
    expect(r.verdict == rs::Verdict::other, "bytes inside an immediate are no displacement");
    Code broken;
    broken.plain(f, {0x53});
    r = rs::confirm(f + 4, TABLE, f, fresh, [&](uint64_t at, cap::Decoded &d) { return broken.decode(at, d); });
    expect(r.verdict == rs::Verdict::unconfirmed, "a function that stops decoding before the candidate is unconfirmed");
}

static void plan_counts(const char *tsv)
{
    cap::Layout l = cap::layout({"vehicle table", "SWOFTY_TEST", cap::Owner::image("g_Sess_VehicleCount", 0x104), vt::MOVES, {}});
    expect(l.ok && l.offset[0] == 0 && l.offset[1] == 4 && l.size == 0x210,
           "the block holds the count at +0 and 64 slots at +4 (8-aligned once the block keeps the owner's alignment)");

    const Build builds[] = {Build::kb, Build::steam_1_0_145, Build::ea, Build::ea_1_0_145};
    expect(rs::expected(vt::SCANS[0], Build::unknown) == -1, "an unknown build has no count");
    for (Build b : builds)
        expect(rs::expected(vt::SCANS[0], b) == 155 && rs::expected(vt::SCANS[1], b) == 170,
               "each known build expects 155 count and 170 table instructions");

    std::ifstream in(tsv);
    if (!in) {
        expect(false, "re/db/relocations/vehicle_table.tsv opens");
        return;
    }
    const std::map<std::string, Build> overlays = {
        {"steam", Build::kb}, {"steam-26566308", Build::steam_1_0_145}, {"ea", Build::ea}, {"ea-1-0-145", Build::ea_1_0_145}};
    std::string line;
    std::getline(in, line);
    int scan_rows = 0, matched = 0, rip_rows[2] = {}, writes = 0, data1 = 0;
    while (std::getline(in, line)) {
        std::vector<std::string> c = split(line);
        if (c.size() < 6)
            continue;
        uint32_t old = uint32_t(std::stoul(c[2], nullptr, 16));
        int scan = old == vt::COUNT_AT ? 0 : old == vt::TABLE_AT ? 1 : -1;
        if (c[1] == "scan") {
            scan_rows++;
            auto b = overlays.find(c[4]);
            matched += b != overlays.end() && scan >= 0 && rs::expected(vt::SCANS[scan], b->second) == std::stol(c[3]);
        } else if (c[1] == "rip" && scan >= 0) {
            rip_rows[scan]++;
        }
        writes += c[1] == "write";
        data1 += c[1] == "data1";
    }
    expect(scan_rows == 8 && matched == 8, "the TSV's 8 scan rows hold the plan's counts for the four builds");
    expect(rip_rows[0] == 155 && rip_rows[1] == 170, "the TSV lists the KB build's 155 count and 170 table instructions");
    expect(writes == 5, "the TSV lists the 5 instructions that write the table or the count");
    expect(data1 == 112, "the TSV lists the 56 + 56 .data1 instructions that read the game's slots");
}

static void mirror()
{
    uint64_t game[vt::GAME_SLOTS] = {}, block[cap::VEHICLES] = {};
    uint8_t game_count = 0, block_count = 0;
    vt::Mirror m{game, &game_count};
    vt::Block b{block, &block_count};
    bool held = true;
    for (uint32_t id = 0; id < 40; id++) {
        held &= vt::mismatch(m, b) < 0;
        vt::on_add(m, id, 0x1000 + id);
        block[id] = 0x1000 + id;
        block_count = uint8_t(id + 1);
    }
    expect(held, "before each of 40 adds the game's slots mirror the block");
    expect(game_count == 32 && game[31] == 0x1000 + 31 && vt::mismatch(m, b) < 0,
           "40 cars: the game's count stops at 32 and its slots hold ids 0 to 31");
    uint32_t freed = 5, last = block_count - 1u;
    block[freed] = block[last];
    expect(vt::mismatch(m, b, int(freed)) < 0, "the remover's swap is the only difference at its hook");
    vt::on_remove(m, b, last);
    block[last] = 0;
    block_count = uint8_t(last);
    expect(game[freed] == 0x1000 + 39 && game_count == 32 && vt::mismatch(m, b) < 0,
           "removing id 5 of 40 moves car 39 into slot 5 of both");
    while (block_count) {
        uint32_t n = block_count - 1u;
        vt::on_remove(m, b, n);
        block[n] = 0;
        block_count = uint8_t(n);
    }
    expect(game_count == 0 && game[0] == 0 && vt::mismatch(m, b) < 0, "the table emptied: both are clear");
    game[3] = 0xbad;
    expect(vt::mismatch(m, b) == 3, "a store the hooks did not make shows as a mismatch");
    game[3] = 0;
    game_count = 1;
    expect(vt::mismatch(m, b) == int(vt::GAME_SLOTS), "a count the hooks did not write shows as a mismatch");
}

int main(int argc, char **argv)
{
    scan_rule();
    plan_counts(argc > 1 ? argv[1] : "../../re/db/relocations/vehicle_table.tsv");
    mirror();
    std::printf("%s\n", failed ? "FAILED" : "all ok");
    return failed ? 1 : 0;
}
