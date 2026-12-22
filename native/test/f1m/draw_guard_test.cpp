// Host unit test of draw.guard's match (native/f1m/common/draw_guard.h): only the one fault in the one RenoirCore build
// is answered.
#include "draw_guard.h"

#include <cstring>
#include <vector>

#include "check.hpp"

using check::expect;

static std::vector<uint8_t> module()
{
    std::vector<uint8_t> m(0x13000, 0);
    uint32_t nt = 0x80, stamp = SWOFTY_F1M_DRAW_STAMP, size = SWOFTY_F1M_DRAW_IMAGE_SIZE;
    memcpy(&m[0x3c], &nt, 4);
    memcpy(&m[nt + 8], &stamp, 4);
    memcpy(&m[nt + 0x50], &size, 4);
    const uint8_t fault[] = {0xf6, 0x40, 0x14, 0x40, 0x0f, 0x85};
    const uint8_t last[] = {0xc6, 0x44, 0x24, 0x30, 0x01, 0x48, 0x8b, 0x8d, 0x68, 0x05, 0x00, 0x00, 0x0f, 0x57, 0xc0};
    memcpy(&m[SWOFTY_F1M_DRAW_FAULT], fault, sizeof fault);
    memcpy(&m[SWOFTY_F1M_DRAW_LAST], last, sizeof last);
    return m;
}

struct Draw {
    std::vector<uint64_t> textures;
    std::vector<uint8_t> frame = std::vector<uint8_t>(0x600, 0), stack = std::vector<uint8_t>(0x100, 0);

    explicit Draw(std::vector<uint64_t> t) : textures(std::move(t))
    {
        auto count = static_cast<uint32_t>(textures.size());
        const uint64_t *at = textures.data();
        memcpy(&frame[SWOFTY_F1M_DRAW_COUNT], &count, 4);
        memcpy(&stack[SWOFTY_F1M_DRAW_TEXTURES], &at, sizeof at);
    }
    uintptr_t resume(const uint8_t *image, uintptr_t offset, uint64_t target, uint64_t rax, uint64_t next) const
    {
        return swofty_f1m_draw_resume(image, offset, target, rax, next, frame.data(), stack.data());
    }
};

// A model of the renderer's loop: an image with no texture is skipped where the current one is checked, and faults where
// the next one is read. Gives the images drawn by submitted batches, and whether a begun batch was left holding none.
static void run(const uint8_t *image, std::vector<uint64_t> textures, const char *what)
{
    Draw d(textures);
    std::vector<uint64_t> batch, drawn, wanted;
    bool begun = true;
    for (size_t i = 0; i < textures.size(); i++) {
        if (!textures[i])
            continue;
        wanted.push_back(textures[i]);
        batch.push_back(textures[i]);
        bool last = i + 1 == textures.size(), submit = last, again = false;
        if (!last && !textures[i + 1]) {
            uintptr_t to = d.resume(image, 0x122e6, 0x14, 0, i + 1);
            expect(to != 0, what);
            submit = true;
            again = to == (uintptr_t)image + SWOFTY_F1M_DRAW_FLUSH;
        }
        if (submit) {
            drawn.insert(drawn.end(), batch.begin(), batch.end());
            batch.clear();
            begun = again;
        }
    }
    expect(drawn == wanted && batch.empty() && (wanted.empty() || !begun), what);
}

int main()
{
    auto m = module();
    const uint8_t *image = m.data();
    const uintptr_t last = (uintptr_t)image + 0x1139e, flush = (uintptr_t)image + 0x113a3;
    Draw two({7, 0});
    expect(two.resume(image, 0x122e6, 0x14, 0, 1) == last, "a last image with no texture resumes as after a last image");
    expect(Draw({7, 0, 0}).resume(image, 0x122e6, 0x14, 0, 1) == last, "so does the first of several at the end");
    expect(Draw({7, 0, 9}).resume(image, 0x122e6, 0x14, 0, 1) == flush, "one with an image after it flushes the batch");
    expect(Draw({7, 0, 0, 9}).resume(image, 0x122e6, 0x14, 0, 1) == flush, "so do several with an image after them");
    expect(!two.resume(image, 0x122e6, 0x14, 0, 2), "an index past the count is left alone");
    expect(!two.resume(image, 0x122e2, 0x14, 0, 1), "another instruction is left alone");
    expect(!two.resume(image, 0x122e6, 0x1014, 0x1000, 1), "a read through a pointer that is not null is");
    expect(!two.resume(image, 0x122e6, 0x18, 0, 1), "another address read is");
    expect(!two.resume(nullptr, 0x122e6, 0x14, 0, 1), "no module is");
    for (size_t at : {size_t{0x88}, size_t{0xd0}, size_t{SWOFTY_F1M_DRAW_FAULT}, size_t{SWOFTY_F1M_DRAW_LAST}}) {
        auto other = module();
        other[at] ^= 1;
        expect(!two.resume(other.data(), 0x122e6, 0x14, 0, 1), "another build of the module is left alone");
    }
    run(image, {0, 2, 3}, "a null first");
    run(image, {1, 0, 3}, "a null in the middle");
    run(image, {1, 2, 0}, "a null last");
    run(image, {1, 0, 0, 4}, "several in the middle");
    run(image, {1, 0, 0}, "several at the end");
    run(image, {0, 0, 3, 0, 5, 0, 0}, "nulls everywhere");
    run(image, {0, 0}, "nothing but nulls");
    return check::done("f1m draw guard");
}
