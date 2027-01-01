#pragma once
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

/* string.guard (STD-native.md): the game's string variant constructor copies an FString (data pointer, then a signed
   32-bit length) into a new variant of type 4 and trusts both: a length of 0 is the only case it checks. A dangling or
   uninitialised string, seen at the end of a race weekend, has a negative length, the copy size comes out near 4 GB and
   the memmove ends the game. The core hooks the constructor and builds the empty variant itself for a source that
   cannot be copied. Plain C that also compiles as C++, with no Windows calls, so the unit test runs on the host. */

#define SWOFTY_F1M_STRING_MAX 0x100000
#define SWOFTY_F1M_STRING_VARIANT_STRING 4

/* Whether the string of `num` characters at `data` can be copied: a length of 0 (the game handles it), or a length of
   1 to SWOFTY_F1M_STRING_MAX whose 2 bytes per character `readable` says can be read. */
static inline int swofty_f1m_string_ok(int32_t num, uint64_t data, int (*readable)(uint64_t, size_t))
{
    if (num == 0)
        return 1;
    if (num < 0 || num > SWOFTY_F1M_STRING_MAX || !data)
        return 0;
    return readable(data, (size_t)num * 2) != 0;
}

/* Appends " <module>+0x<offset>" to the caller list in `out`. Only the file name of `path` is kept, so that no folder
   of the player's reaches the log. */
static inline void swofty_f1m_string_caller(char *out, size_t cap, const char *path, uint64_t offset)
{
    const char *name = path;
    for (const char *c = path; *c; c++)
        if (*c == '\\' || *c == '/')
            name = c + 1;
    const size_t used = strlen(out);
    if (used + 1 < cap)
        snprintf(out + used, cap - used, " %s+0x%llx", name, (unsigned long long)offset);
}

/* The empty string variant, as the game builds it for a length of 0: type 4, no data, no length, no capacity. */
static inline void swofty_f1m_string_empty(uint8_t *variant)
{
    uint32_t type = SWOFTY_F1M_STRING_VARIANT_STRING;
    memset(variant, 0, 0x18);
    memcpy(variant, &type, sizeof type);
}
