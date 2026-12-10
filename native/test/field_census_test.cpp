// Host-native unit test for the core's field census (native/src/core/diagnostics/field_census_logic.hpp).
// Built and run by native/test/run_tests.sh field_census.

#include "core/diagnostics/field_census_logic.hpp"

#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <memory>
#include <string>
#include <vector>

namespace fc = runtime::field_census;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    char error[128];
    {
        fc::Spec s;
        bool ok = fc::parse("vehsys:*0x146ce66f0:0xb0:0x290,table:0x146ce8720:0:0x200", s, error, sizeof error);
        expect(ok && s.count == 2, "two watches parse");
        expect(!std::strcmp(s.watches[0].name, "vehsys") && s.watches[0].deref && s.watches[0].at == 0x146ce66f0 &&
                   s.watches[0].lo == 0xb0 && s.watches[0].hi == 0x290,
               "a pointer watch keeps its name, address and range");
        expect(!std::strcmp(s.watches[1].name, "table") && !s.watches[1].deref && s.watches[1].lo == 0 &&
                   s.watches[1].hi == 0x200,
               "a fixed watch is not dereferenced");
    }
    {
        fc::Spec s;
        expect(!fc::parse("", s, error, sizeof error), "an empty spec is refused");
        expect(!fc::parse("x:0x1000:0x10", s, error, sizeof error), "a watch without hi is refused");
        expect(!fc::parse("x:0x1000:0x20:0x10", s, error, sizeof error), "hi below lo is refused");
        expect(!fc::parse("x:0:0:0x10", s, error, sizeof error), "address 0 is refused");
        expect(!fc::parse("x:0x1000:0:0x10001", s, error, sizeof error), "a range past 64 KiB is refused");
        expect(!fc::parse(":0x1000:0:8", s, error, sizeof error), "a watch without a name is refused");
        expect(!fc::parse("x:0x1000:0:8;y:0x2000:0:8", s, error, sizeof error), "a separator other than , is refused");
        expect(!fc::parse("a:1:0:8,b:1:0:8,c:1:0:8,d:1:0:8,e:1:0:8,f:1:0:8,g:1:0:8,h:1:0:8,i:1:0:8", s, error, sizeof error),
               "a ninth watch is refused");
        expect(fc::parse("a_long_watch_name_here:0x1000:0:8", s, error, sizeof error) &&
                   std::strlen(s.watches[0].name) == fc::NAME_SIZE - 1,
               "a long name is cut to the name size");
    }
    {
        uint64_t key = fc::pack(0x14063e370, 0x178, 3);
        expect(fc::key_rip(key) == 0x14063e370 && fc::key_offset(key) == 0x178 && fc::key_watch(key) == 3,
               "a key keeps rip, offset and watch");
        expect(fc::pack(0x14063e370, 0x178, 3) != fc::pack(0x14063e370, 0x180, 3), "the offset is part of the key");
    }
    {
        fc::Spec s;
        fc::parse("a:*0x1000:0xb0:0x188,b:0x5000:0:0x100", s, error, sizeof error);
        std::atomic<uint64_t> bases[fc::MAX_WATCHES] = {};
        fc::Hit h = fc::match(bases, s, 0x2000b0);
        expect(!h.hit, "a watch without a base matches nothing");
        bases[0] = 0x200000;
        bases[1] = 0x5000;
        h = fc::match(bases, s, 0x2000b0);
        expect(h.hit && h.watch == 0 && h.offset == 0xb0, "the first byte of a range matches");
        h = fc::match(bases, s, 0x200187);
        expect(h.hit && h.offset == 0x187, "the last byte of a range matches");
        expect(!fc::match(bases, s, 0x200188).hit && !fc::match(bases, s, 0x2000af).hit, "bytes outside the range do not");
        h = fc::match(bases, s, 0x50ff);
        expect(h.hit && h.watch == 1 && h.offset == 0xff, "the second watch matches");
    }
    {
        auto t = std::make_unique<fc::Table>();
        uint64_t a = fc::pack(0x140001000, 0xb0, 0), b = fc::pack(0x140002000, 0x180, 0);
        expect(t->note(a, fc::KIND_READ) && t->note(a, fc::KIND_WRITE) && t->note(b, fc::KIND_READ), "notes keep");
        expect(t->size() == 2, "the same key is kept once");
        std::vector<std::string> seen;
        t->each_new([&](uint64_t k, uint8_t kind, uint32_t hits) {
            seen.push_back(std::to_string(fc::key_offset(k)) + " " + fc::kind_text(kind) + " " + std::to_string(hits));
        });
        expect(seen.size() == 2, "each new key is reported");
        bool both = false;
        for (auto &line : seen)
            both |= line == "176 read+write 2";
        expect(both, "kinds and hits add up");
        seen.clear();
        t->each_new([&](uint64_t, uint8_t, uint32_t) { seen.push_back("again"); });
        expect(seen.empty(), "a reported key is not reported again");
        expect(!t->note(0, fc::KIND_READ), "key 0 is not kept");
        for (uint64_t i = 1; i <= fc::SLOTS; i++)
            t->note(fc::pack(0x140000000 + i, 0, 0), fc::KIND_READ);
        expect(t->size() == fc::SLOTS && t->dropped() > 0, "a full table drops new keys and counts them");
    }
    expect(fc::kind_of(0) == fc::KIND_READ && fc::kind_of(1) == fc::KIND_WRITE && fc::kind_of(8) == fc::KIND_EXECUTE,
           "access codes map to kinds");
    {
        fc::Spec s;
        bool ok = fc::parse("pit:@pit.sys:0x60:0x320,mgr:@pit.mgr:0:0xca0,vs:*0x146ce86b0:0xb0:0x290", s, error, sizeof error);
        expect(ok && s.count == 3, "published and global watches parse together");
        expect(!std::strcmp(s.watches[0].key, "pit.sys") && !s.watches[0].at && !s.watches[0].deref && s.watches[0].lo == 0x60 &&
                   s.watches[0].hi == 0x320,
               "a published watch keeps its key and range");
        expect(!s.watches[2].key[0] && s.watches[2].deref, "a global watch has no key");
        expect(!fc::parse("x:@:0:8", s, error, sizeof error), "an empty key is refused");
        expect(!fc::parse("x:@pit.sys:0x20:0x10", s, error, sizeof error), "a published watch needs lo below hi");
        expect(!fc::parse("x:@pit/sys:0:8", s, error, sizeof error), "a key character outside [A-Za-z0-9._-] is refused");
        expect(!fc::parse("x:@key.of.16.chars_:0:8", s, error, sizeof error) && std::strstr(error, "at most 15"),
               "a key longer than 15 characters is refused, not cut");
        expect(fc::parse("x:@key.of.15.chars:0:8", s, error, sizeof error), "a 15-character key parses");
    }
    {
        auto b = std::make_unique<fc::Board>();
        expect(!b->find("pit.sys"), "nothing is published at first");
        expect(b->publish("pit.sys", 0x2000) && b->publish("pit.mgr", 0x3000), "two keys publish");
        expect(b->find("pit.sys") == 0x2000 && b->find("pit.mgr") == 0x3000, "each key finds its object");
        char key[] = "pit.sys";
        expect(b->publish(key, 0x4000) && b->find("pit.sys") == 0x4000, "the latest publish of a key wins, by text");
        expect(b->publish("pit.sys", 0) && !b->find("pit.sys") && b->find("pit.mgr") == 0x3000, "0 withdraws one key");
        expect(!b->publish(nullptr, 1) && !b->publish("", 1), "a key is needed");
        static char keys[14][4];
        for (int i = 0; i < 14; i++) {
            std::snprintf(keys[i], sizeof keys[i], "k%d", i + 2);
            b->publish(keys[i], 1);
        }
        expect(b->dropped() == 0 && b->find("k15") == 1, "16 keys fit");
        expect(!b->publish("k16", 1) && b->dropped() == 1 && !b->find("k16"), "a 17th key is dropped and counted");
    }

    if (failed) {
        std::printf("%d failed\n", failed);
        return 1;
    }
    std::printf("all passed\n");
    return 0;
}
