// Installs a redirect and a site on one real call through the loader's PatchSet and checks what each step leaves in the
// code: both run, a rollback puts the game's own bytes back in the right order, and a kept redirect survives one.
#include "core/runtime/loader/patch_set.hpp"

#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <cstring>

#include "core/diagnostics/perf.hpp"
#include "core/runtime/hook_errors.hpp"
#include "core/runtime/loader/bindings.hpp"
#include "core/runtime/loader/code_encryption.hpp"
#include "core/runtime/loader/hook_pool.hpp"
#include "core/runtime/loader/image.hpp"

namespace perf {

std::atomic<bool> g_live{false};
uint32_t probe(const std::string &, const std::string &) { return 0; }
std::string owner_of(const void *) { return "test"; }
void enter(uint32_t) {}
void leave() {}

}

namespace runtime {

std::string hook_error(const safetyhook::InlineHook::Error &e) { return "inline hook error " + std::to_string(e.type); }
std::string hook_error(const safetyhook::MidHook::Error &e) { return "mid hook error " + std::to_string(e.type); }

namespace loader {

GameImage &image()
{
    static GameImage i;
    return i;
}
bool GameImage::in_exec(uintptr_t) const { return true; }

CodeEncryption &code()
{
    static CodeEncryption c;
    return c;
}
bool CodeEncryption::page_encrypted(uintptr_t) const { return false; }

BindingSet &bindings() { std::abort(); }
Binding *BindingSet::find(const std::string &) { return nullptr; }

HookPool &hook_pool()
{
    static HookPool p;
    return p;
}
void HookPool::dump_free_regions_near(uintptr_t) {}
const char *alloc_error(safetyhook::Allocator::Error) { return "no memory in range"; }
std::string target_bytes(uintptr_t) { return "-"; }

}
}

using namespace runtime::loader;

static int fails;

static void expect(bool ok, const char *what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    fails += !ok;
}

using Fn = int (*)();

static Fn game_callee;
static int sited;

static int redirected() { return game_callee() + 100; }
static void site(SwoftyContext *) { sited++; }

// caller: sub rsp,0x28; call callee; add rsp,0x28; ret. The callee, 0x80 bytes on, returns 1.
struct Call {
    static constexpr size_t SIZE = 0x100, CALL = 4, CALLEE = 0x80;

    explicit Call(uint8_t *page) : code(page)
    {
        const uint8_t caller[] = {0x48, 0x83, 0xEC, 0x28, 0xE8, 0, 0, 0, 0, 0x48, 0x83, 0xC4, 0x28, 0xC3};
        const uint8_t callee[] = {0xB8, 0x01, 0x00, 0x00, 0x00, 0xC3};
        int32_t rel = CALLEE - (CALL + 5);
        memset(code, 0xCC, SIZE);
        memcpy(code, caller, sizeof caller);
        memcpy(code + CALL + 1, &rel, sizeof rel);
        memcpy(code + CALLEE, callee, sizeof callee);
        memcpy(before, code, SIZE);
    }
    uintptr_t at() const { return reinterpret_cast<uintptr_t>(code + CALL); }
    int run() const { return reinterpret_cast<Fn>(code)(); }
    bool untouched() const { return !memcmp(code, before, SIZE); }

    uint8_t *code;
    uint8_t before[SIZE];
};

static bool installs(uint32_t kind, uintptr_t at, void *handler, void **orig)
{
    static Mixin mixins[8];
    static size_t used;
    Mixin &m = mixins[used++];
    m = {"call_Test", kind, 0, handler, orig, at};
    Group g{kind, at, 5, {{0, &m}}};
    const char *err = patches.install(g);
    if (err)
        printf("      install of kind %u: %s\n", kind, err);
    return !err;
}

static bool redirect(const Call &c)
{
    return installs(SWOFTY_MIXIN_REDIRECT, c.at(), reinterpret_cast<void *>(redirected), reinterpret_cast<void **>(&game_callee));
}

static bool add_site(const Call &c) { return installs(SWOFTY_MIXIN_SITE, c.at(), reinterpret_cast<void *>(site), nullptr); }

static void rolls_back(Call c)
{
    sited = 0;
    expect(c.run() == 1, "rollback: the call reaches the game's callee before anything installs");
    expect(redirect(c) && add_site(c), "rollback: a redirect and then a site install on one call");
    expect(c.run() == 101 && sited == 1, "rollback: the site runs once and the call goes on to the redirect");

    uintptr_t start = 0;
    auto *first = patches.original_bytes(c.at(), start);
    expect(first && (*first)[c.at() - start] == 0xE8, "original bytes: the call still reads as a call under both");
    auto *rel = patches.original_bytes(c.at() + 1, start);
    expect(rel && start == c.at() + 1 && rel->size() == 4 && !memcmp(rel->data(), c.before + Call::CALL + 1, 4),
           "original bytes: the target is the game's, not the redirect's");

    patches.rollback();
    expect(c.untouched(), "rollback: every byte is the game's again");
    expect(c.run() == 1 && sited == 1, "rollback: the call reaches the game's callee and neither handler runs");
    expect(!patches.original_bytes(c.at(), start) && !patches.original_bytes(c.at() + 1, start),
           "rollback: nothing is held on the call");
}

static void keeps_the_redirect(Call c)
{
    sited = 0;
    expect(redirect(c), "keep: a redirect installs");
    patches.keep();
    expect(c.run() == 101, "keep: the redirect runs");
    expect(add_site(c) && c.run() == 101 && sited == 1, "keep: a site of a later pass installs on top of it and both run");
    patches.rollback();
    expect(c.run() == 101 && sited == 1, "keep: a rollback of the later pass takes the site and leaves the redirect");
    expect(add_site(c) && c.run() == 101 && sited == 2, "keep: a site can install there again");
}

int main()
{
    auto *page = static_cast<uint8_t *>(VirtualAlloc(nullptr, 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE));
    if (!page) {
        printf("FAIL: no memory for the test code\n");
        return 1;
    }
    rolls_back(Call(page));
    keeps_the_redirect(Call(page + Call::SIZE));
    printf("%s (%d failure(s))\n", fails ? "FAILED" : "ALL PASSED", fails);
    return fails != 0;
}
