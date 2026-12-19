#include "terrain.h"

// Average the source footprint and swizzle BGRA into tightly packed RGBA.
// Recording and replay share this exact representation.
extern "C" __global__ void normalize(const uchar4* in, int sw, int sh, uchar4* out, int w, int h) {
    int x = blockIdx.x * blockDim.x + threadIdx.x;
    int y = blockIdx.y * blockDim.y + threadIdx.y;
    if (x >= w || y >= h) return;
    int left = x * sw / w, right = (x + 1) * sw / w;
    int top = y * sh / h, bottom = (y + 1) * sh / h;
    uint3 sum = {};
    for (int j = top; j < bottom; ++j) {
        for (int i = left; i < right; ++i) {
            uchar4 p = in[j * sw + i];
            sum.x += p.z;
            sum.y += p.y;
            sum.z += p.x;
        }
    }
    int n = (right - left) * (bottom - top);
    out[y * w + x] = make_uchar4(sum.x / n, sum.y / n, sum.z / n, 255);
}

// The upper lip is often hidden by coins and Ade. The lower gold rim is
// exposed, even when the screen is dimmed. A local peak in green flanked
// by red carpet above and dark trim below rejects highlights in the scenery.
__device__ bool lower_rim(const uchar4* p, int w, int band) {
    const uchar4 gold = *p;
    if (gold.x < 72 || gold.x + 20 < gold.y || 10 * gold.y < 6 * gold.x ||
        10 * gold.z > 7 * gold.y) return false;
    if (gold.y <= p[-w].y || gold.y < p[w].y) return false;
    const uchar4 red = p[-max(2, band / 4) * w];
    const uchar4 trim = p[max(2, band / 6) * w];
    const uchar4 base = p[(2 * band / 3) * w];
    // The blue shield and Rush glow tint the carpet around the player.
    return red.x >= 40 && 3 * red.x > 4 * red.y && 3 * red.x > 4 * red.z &&
           gold.y > red.y + 25 && gold.y > trim.y + 25 &&
           base.x < 125 && base.y < 132;
}

// Grid Y indexes independent images. Live calls always use a depth of one.
__device__ const uchar4* frame_pixels(const uchar4* pixels, int w, int h) {
    return pixels + blockIdx.y * w * h;
}

// Each block finds the longest nearly continuous platform lip in one row.
extern "C" __global__ void find_rows(const uchar4* pixels, int w, int h, Edge* rows) {
    extern __shared__ unsigned char mask[];
    pixels = frame_pixels(pixels, w, h);
    rows += blockIdx.y * h;
    const int y = first_row(h) + blockIdx.x;
    for (int x = threadIdx.x; x < w; x += blockDim.x) {
        // The rims are 15 pixels apart at a 740-pixel capture height.
        const int band = max(4, (h + 25) / 50);
        mask[x] = lower_rim(pixels + (y + band) * w + x, w, band);
    }
    __syncthreads();
    if (threadIdx.x != 0) return;
    Edge best{};
    const int gap = max(2, w / 60);
    int first = 0, last = -gap - 1, hits = 0;
    for (int x = 0; x < w; ++x) {
        if (!mask[x]) continue;
        if (x - last > gap) { first = x; hits = 0; }
        last = x;
        ++hits;
        if (hits > best.support && hits >= max(12, w / 30) && hits * 4 >= (x + 1 - first) * 3)
            best = {first, x + 1, y, hits};
    }
    rows[y] = best;
}

extern "C" __global__ void best_row(const Edge* rows, int h, Scene* best) {
    // A single warp scans just the calibrated band. Give ties to the
    // earliest row, exactly as in the original ascending scan.
    rows += blockIdx.y * h;
    int key = 0;
    for (int y = first_row(h) + threadIdx.x; y < end_row(h); y += 32) {
        int hits = rows[y].support;
        if (hits) key = max(key, (hits << 16) | (65535 - y));
    }
    int winner = __reduce_max_sync(0xffffffff, key);
    if (threadIdx.x == 0)
        best[blockIdx.y].edge = winner ? rows[65535 - (winner & 65535)] : Edge{};
}

#include "scene.cuh"
