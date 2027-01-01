// Host unit test of string.guard's bounds check (native/f1m/common/string_guard.h): which string sources the game's own
// copy is left to, and what the empty variant looks like.
#include "string_guard.h"

#include <cstring>

#include "check.hpp"

using check::expect;

static size_t asked = 0;
static int answer = 1;

static int readable(uint64_t, size_t n)
{
    asked = n;
    return answer;
}

int main()
{
    answer = 1;
    expect(swofty_f1m_string_ok(0, 0, readable), "a length of 0 is the game's own case, whatever the pointer");
    expect(swofty_f1m_string_ok(0, 0x1000, readable), "a length of 0 with a pointer is too");
    asked = 0;
    expect(swofty_f1m_string_ok(5, 0x1000, readable) && asked == 10, "a short string is copied when its 10 bytes can be read");
    expect(swofty_f1m_string_ok(SWOFTY_F1M_STRING_MAX, 0x1000, readable) && asked == (size_t)SWOFTY_F1M_STRING_MAX * 2,
           "the largest length allowed is checked at 2 bytes per character");
    asked = 0;
    expect(!swofty_f1m_string_ok(SWOFTY_F1M_STRING_MAX + 1, 0x1000, readable) && asked == 0,
           "a length past the limit is refused without a read");
    expect(!swofty_f1m_string_ok((int32_t)0xb121ab00, 0x3b1234980ull, readable),
           "the George_37 length 0xb121ab00 (negative) is refused");
    expect(!swofty_f1m_string_ok(-1, 0x1000, readable), "a length of -1 is refused");
    expect(!swofty_f1m_string_ok(3, 0, readable), "a null pointer with a length is refused");
    answer = 0;
    expect(!swofty_f1m_string_ok(3, 0x1000, readable), "a data pointer that cannot be read is refused");
    uint8_t v[0x20];
    memset(v, 0xee, sizeof v);
    swofty_f1m_string_empty(v);
    uint32_t type = 0;
    memcpy(&type, v, 4);
    bool zero = true;
    for (int i = 4; i < 0x18; i++)
        zero = zero && v[i] == 0;
    expect(type == 4 && zero && v[0x18] == 0xee,
           "the empty variant is type 4 with the first 0x18 bytes otherwise zero, nothing past");
    char callers[48] = "";
    swofty_f1m_string_caller(callers, sizeof callers, "C:\\Users\\someone\\Game\\F1Manager24.exe", 0x2191702);
    swofty_f1m_string_caller(callers, sizeof callers, "cohtml.dll", 0x10);
    expect(!strcmp(callers, " F1Manager24.exe+0x2191702 cohtml.dll+0x10"),
           "each caller is its module's file name and offset, with no folder");
    for (int i = 0; i < 8; i++)
        swofty_f1m_string_caller(callers, sizeof callers, "cohtml.dll", 0x10);
    expect(strlen(callers) == sizeof callers - 1, "the list stops at its buffer");
    return check::done("f1m string guard");
}
