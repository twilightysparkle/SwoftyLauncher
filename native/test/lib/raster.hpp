#pragma once

// A CPU rasteriser for the overlay's draw list, with the blend and SDF maths of its pixel shader, for host tests
// that write what they drew to a PNG.

#include "core/hud/hud_drawlist.hpp"
#include "core/hud/hud_image.hpp"
#include "core/hud/hud_png.hpp"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <map>
#include <string>
#include <vector>

namespace test_raster {

inline void raster(const hud::drawlist::Frame &f, const std::map<int, const hud::img::Pixels *> &tex, std::vector<float> &px,
                   int W, int H)
{
    for (const hud::drawlist::Batch &b : f.batches) {
        auto it = tex.find(b.tex);
        const hud::img::Pixels *t = it == tex.end() ? nullptr : it->second;
        auto sample = [&](float u, float v) {
            float x = u * float(t->width) - 0.5f, y = v * float(t->height) - 0.5f;
            int x0 = int(std::floor(x)), y0 = int(std::floor(y));
            float fx = x - float(x0), fy = y - float(y0);
            auto at = [&](int xx, int yy) {
                xx = std::clamp(xx, 0, int(t->width) - 1), yy = std::clamp(yy, 0, int(t->height) - 1);
                return float(t->rgba[size_t(yy) * t->width + size_t(xx)]) / 255.0f;
            };
            return (at(x0, y0) * (1 - fx) + at(x0 + 1, y0) * fx) * (1 - fy) +
                   (at(x0, y0 + 1) * (1 - fx) + at(x0 + 1, y0 + 1) * fx) * fy;
        };
        for (uint32_t i = b.first; i + 2 < b.first + b.count; i += 3) {
            const hud::drawlist::Vertex &a = f.verts[i], &bb = f.verts[i + 1], &c = f.verts[i + 2];
            float ar = (bb.x - a.x) * (c.y - a.y) - (bb.y - a.y) * (c.x - a.x);
            if (std::fabs(ar) < 1e-8f)
                continue;
            float dudx = ((bb.u - a.u) * (c.y - a.y) - (c.u - a.u) * (bb.y - a.y)) / ar;
            float dudy = (-(bb.u - a.u) * (c.x - a.x) + (c.u - a.u) * (bb.x - a.x)) / ar;
            int x0 = std::max(0, int(std::floor(std::min({a.x, bb.x, c.x})))),
                x1 = std::min(W, int(std::ceil(std::max({a.x, bb.x, c.x}))));
            int y0 = std::max(0, int(std::floor(std::min({a.y, bb.y, c.y})))),
                y1 = std::min(H, int(std::ceil(std::max({a.y, bb.y, c.y}))));
            for (int y = y0; y < y1; y++)
                for (int x = x0; x < x1; x++) {
                    float sx = float(x) + 0.5f, sy = float(y) + 0.5f;
                    float w1 = ((sx - a.x) * (c.y - a.y) - (sy - a.y) * (c.x - a.x)) / ar;
                    float w2 = ((bb.x - a.x) * (sy - a.y) - (bb.y - a.y) * (sx - a.x)) / ar;
                    float w0 = 1 - w1 - w2;
                    if (w0 < -1e-6f || w1 < -1e-6f || w2 < -1e-6f)
                        continue;
                    float col[4];
                    for (int k = 0; k < 4; k++)
                        col[k] = (float((a.rgba >> (8 * k)) & 0xff) * w0 + float((bb.rgba >> (8 * k)) & 0xff) * w1 +
                                  float((c.rgba >> (8 * k)) & 0xff) * w2) /
                                 255.0f;
                    float al = 1;
                    if ((a.mode & 0xff) == hud::drawlist::SDF && t) {
                        float u = a.u * w0 + bb.u * w1 + c.u * w2, v = a.v * w0 + bb.v * w1 + c.v * w2;
                        float d = sample(u, v);
                        float fw = std::max((std::fabs(dudx) + std::fabs(dudy)) * float(t->width) / 8.0f, 1e-5f);
                        float e = 0.5f - float((a.mode >> 8) & 255) / 510.0f,
                              h = fw * (0.5f + float((a.mode >> 16) & 255) / 16.0f);
                        float tt = std::clamp((d - (e - h)) / (2 * h), 0.0f, 1.0f);
                        al = tt * tt * (3 - 2 * tt);
                    }
                    float sa = al * col[3];
                    float *dst = &px[(size_t(y) * size_t(W) + size_t(x)) * 3];
                    for (int k = 0; k < 3; k++)
                        dst[k] = al * col[k] * col[3] + dst[k] * (1 - sa);
                }
        }
    }
}

inline bool write_png(const std::vector<float> &px, int W, int H, const std::string &path)
{
    std::vector<uint8_t> rgb(px.size());
    for (size_t i = 0; i < px.size(); i++)
        rgb[i] = uint8_t(std::clamp(px[i], 0.0f, 1.0f) * 255 + 0.5f);
    std::string png = hud::png::encode_rgb(rgb.data(), W, H);
    FILE *fp = fopen(path.c_str(), "wb");
    if (!fp)
        return false;
    fwrite(png.data(), 1, png.size(), fp);
    fclose(fp);
    return true;
}

}
