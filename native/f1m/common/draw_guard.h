#pragma once
#include <stddef.h>
#include <stdint.h>
#include <string.h>

/* The game's UI renderer (RenoirCore, under cohtml) draws images in batches. After each image it reads a flag of the
   next image's texture to see whether that one joins the batch, without the null check it makes for the current image:
   an image whose texture did not resolve ends the game with an access violation reading 0x14. The answer is one of two
   paths the function itself takes, and the next pass meets the null texture where it is checked and skips it. When an
   image with a texture follows, the batch is submitted and a new one begun, as when the next image cannot join. When
   none does, the batch is submitted as after a last image, so that no batch is begun which nothing would submit. Only
   for the one RenoirCore build the game ships, matched by its PE header and the bytes at both places. Plain C that also
   compiles as C++, with no Windows calls, so the unit test runs on the host. */

#define SWOFTY_F1M_DRAW_STAMP 0x660de9a6u
#define SWOFTY_F1M_DRAW_IMAGE_SIZE 0x1f9000u
#define SWOFTY_F1M_DRAW_FAULT 0x122e6u
#define SWOFTY_F1M_DRAW_LAST 0x1139eu
#define SWOFTY_F1M_DRAW_FLUSH 0x113a3u
#define SWOFTY_F1M_DRAW_FIELD 0x14u
/* The draw's image count, from rbp, and its array of textures, from rsp. */
#define SWOFTY_F1M_DRAW_COUNT 0x560u
#define SWOFTY_F1M_DRAW_TEXTURES 0x78u
#define SWOFTY_F1M_DRAW_MAX 0x10000u

static inline uint32_t swofty_f1m_draw_u32(const uint8_t *p)
{
    uint32_t v;
    memcpy(&v, p, sizeof v);
    return v;
}

/* Where to resume a fault at `image` + `offset` reading `target` with registers `rax`, `rcx` (the next image's index),
   `rbp` and `rsp`, or 0 when it is not this one. `image` is the start of the mapped module the faulting instruction is
   in. */
static inline uintptr_t swofty_f1m_draw_resume(const uint8_t *image, uintptr_t offset, uint64_t target, uint64_t rax,
                                               uint64_t rcx, const uint8_t *rbp, const uint8_t *rsp)
{
    static const uint8_t fault[] = {0xf6, 0x40, 0x14, 0x40, 0x0f, 0x85};
    static const uint8_t last[] = {0xc6, 0x44, 0x24, 0x30, 0x01, 0x48, 0x8b, 0x8d, 0x68, 0x05, 0x00, 0x00, 0x0f, 0x57, 0xc0};
    if (!image || offset != SWOFTY_F1M_DRAW_FAULT || rax != 0 || target != SWOFTY_F1M_DRAW_FIELD)
        return 0;
    uint32_t nt = swofty_f1m_draw_u32(image + 0x3c);
    if (nt > 0x1000 || swofty_f1m_draw_u32(image + nt + 8) != SWOFTY_F1M_DRAW_STAMP ||
        swofty_f1m_draw_u32(image + nt + 0x50) != SWOFTY_F1M_DRAW_IMAGE_SIZE)
        return 0;
    if (memcmp(image + SWOFTY_F1M_DRAW_FAULT, fault, sizeof fault) != 0 ||
        memcmp(image + SWOFTY_F1M_DRAW_LAST, last, sizeof last) != 0)
        return 0;
    uint32_t count = swofty_f1m_draw_u32(rbp + SWOFTY_F1M_DRAW_COUNT);
    if (count > SWOFTY_F1M_DRAW_MAX || rcx >= count)
        return 0;
    const uint8_t *textures;
    memcpy(&textures, rsp + SWOFTY_F1M_DRAW_TEXTURES, sizeof textures);
    for (uint64_t i = rcx + 1; i < count; i++) {
        uint64_t texture;
        memcpy(&texture, textures + i * sizeof texture, sizeof texture);
        if (texture)
            return (uintptr_t)image + SWOFTY_F1M_DRAW_FLUSH;
    }
    return (uintptr_t)image + SWOFTY_F1M_DRAW_LAST;
}
