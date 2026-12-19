// The mint crosses on a chocolate heal move with Ade even while she
// rotates. Sample both arms to reject green edges and isolated sparkles.
__device__ bool mint(uchar4 p) {
    return p.x >= 178 && p.x <= 196 && p.y >= 246 && p.z >= 182 && p.z <= 201;
}

__device__ int healing_cross(View v, int x, int y) {
    if (!mint(v(x, y))) return 0;
    if (mint(v(x - 7, y - 7)) && mint(v(x + 7, y - 7)) &&
        mint(v(x - 7, y + 7)) && mint(v(x + 7, y + 7))) return 0;
    int n = 1;
    for (int d = 3; d <= 5; d += 2) {
        n += mint(v(x - d, y)) + mint(v(x + d, y));
        n += mint(v(x, y - d)) + mint(v(x, y + d));
    }
    return n;
}

__device__ int healing_group(View v, int x, int y) {
    int l = healing_cross(v, x - 23, y - 25);
    int m = healing_cross(v, x, y);
    if (l < 7 && m < 7) return 0;
    int r = healing_cross(v, x + 23, y - 44);
    return (l >= 7) + (m >= 7) + (r >= 7) >= 2 ? l + m + r : 0;
}

// Adjacent rabbits have touching black bases. Verify three separate
// red outlines above the pedestals without sharing pixels between them.
__device__ int rabbit_outline(View v, int x) {
    int red = 0;
    for (int u = x - 18; u <= x + 18; u += 2) {
        for (int y = 510; y < 551; y += 2) {
            uchar4 p = v(u, y);
            red += p.x >= 145 && p.y < 44 && p.z < 53;
        }
    }
    return red;
}

// The mint overlay lifts black costume ink along a narrow RGB ramp.
// Use the silhouette all the way down to the foot, including tinted rows.
__device__ bool healing_ink(uchar4 p) {
    int r = p.x, g = p.y, b = p.z;
    return r >= 12 && r <= 140 && abs(100 * b - 108 * r) < 600 &&
           abs(100 * g - 152 * r) < 1000;
}

enum class Pose { Normal, Healing, Rotating, Blink };

// Estimate the lower contact point from contiguous rows of costume ink.
// Clip the search before the platform's lower rim. A tinted face needs
// stronger evidence, including colored ink and a visible foot.
__device__ bool add_pose(View v, Scene* s, const int* cyan_rows, int peak,
                         int x, int y, int q, Pose pose) {
    bool rotating = pose == Pose::Rotating;
    // During the flip much of the costume lies above the face. A
    // cross can hide a full band between the face and lower outline.
    // All lanes in the first warp follow the same trial pose. Reduce
    // each row before applying the original early exit and contact rules.
    int lane = threadIdx.x;
    int top = rotating ? y - 28 : y - 3;
    int bottom = rotating ? y + 42 : min(y + 57, 594);
    int fy = 0, fx = 0, misses = 0, ink_count = 0, colored = 0;
    for (int j = top; j <= bottom; ++j) {
        int hits = 0, sum = 0, tinted_hits = 0;
        for (int u = max(x - 49, 233) + lane; u <= min(x + 45, 327); u += 32) {
            uchar4 p = v(u, j);
            bool tinted = (rotating || pose == Pose::Healing) && healing_ink(p);
            if (tinted || (pose == Pose::Blink ? ink(p) : p.x < 21 && p.y < 21 && p.z < 25)) {
                hits++;
                sum += u;
                tinted_hits += tinted;
            }
        }
        hits = __reduce_add_sync(0xffffffff, hits);
        sum = __reduce_add_sync(0xffffffff, sum);
        colored += __reduce_add_sync(0xffffffff, tinted_hits);
        if (hits >= 3 && hits < 71) {
            fy = j;
            fx = sum / hits;
            misses = 0;
            ink_count += hits;
        } else if (!rotating && ++misses >= (y > 526 ? 5 : 3))
            break;
    }
    bool contact = fy >= y + (rotating ? 12 : 16);
    if (ink_count < 82 ||
        (pose == Pose::Healing && (colored < 70 || ink_count < 200 || !contact)) ||
        (rotating && (colored < 120 || ink_count < 260 || !contact)))
        return false;
    if (lane == 0) add(s, PLAYER, x - 22, y - 22, x + 23, y + 23, q);
    if (lane == 0 && contact) add(s, FEET, fx - 3, fy - 2, fx + 4, fy + 3, min(q, ink_count / 4));
    int cyan = 0;
    for (int j = max(0, peak - 81) + lane; j <= min(peak + 81, BOTTOM - TOP - 1); j += 32)
        cyan += cyan_rows[j];
    cyan = __reduce_add_sync(0xffffffff, cyan);
    if (lane == 0 && cyan > 260) add(s, BUBBLE, x - 65, y - 61, x + 66, y + 70, min(100, cyan / 5));
    return true;
}

// During a damage blink the sprite becomes translucent. Match local
// contrast across both diagonal yellow ear trims in the tilted jump.
__device__ bool trim_edge(uchar4 p, uchar4 outline) {
    // Reject saturated coin trails and their bright orange borders.
    return p.y < 245 && outline.y < 90 && p.y > p.z + 28 &&
           p.x < p.y + 40 && p.y > outline.y + 24;
}

__device__ int ear_pair(View v, int y) {
    int left = 0, right = 0;
    for (int k = 0; k < 7; ++k) {
        int x = 296 - (k + 1) / 2, j = y - 3 + k;
        uchar4 border = v(x + 4, j);
        left += trim_edge(v(x, j), border) || trim_edge(v(x - 1, j), border);
        int u = 325 - 2 * k, t = y + 5 + (k + 1) / 2;
        right += trim_edge(v(u, t), v(u, t - 2)) || trim_edge(v(u, t - 1), v(u, t - 3));
    }
    return min(left, right) >= 5 ? left + right : 0;
}


// One warp per image row, with coalesced reads across the player band.
// Each lane also tests one horizontal offset for the healing crosses.
extern "C" __global__ void pose_rows(const uchar4* pixels, int w, int h, const Scene* scene, PoseRow* rows) {
    const Scene* s = scene + blockIdx.y;
    const int i = blockIdx.x * (blockDim.x / 32) + threadIdx.x / 32;
    if (i >= POSE_ROWS || s->fragments < 0) return;
    const int lane = threadIdx.x % 32;
    const View v{frame_pixels(pixels, w, h), w, h};
    int y = TOP + i, sx = 0, n = 0, cyan = 0, back = 0, sum = 0;
    int tinted = 0, tx = 0, mint_pixels = 0, irises = 0;
    for (int x = 214 + lane; x <= 356; x += 32) {
        uchar4 p = v(x, y);
        bool face = p.x >= 236 && p.x <= 249 && p.y >= 210 && p.y <= 224 && p.z >= 190 &&
                    p.z <= 207 && p.y > p.z + 9;
        bool warm = s->rush >= 0 && p.x >= 236 && p.y >= 208 && p.y <= 230 && p.z >= 182 &&
                    p.z <= 210 && p.x >= p.y + 16 && p.y > p.z + 12;
        if (x >= 239 && x <= 332 && (face || warm)) {
            n++;
            sx += x;
        }
        // In the glow, red and green trade intensity while the
        // blue channel of the face stays near 200.
        if (x >= 239 && x <= 332) {
            // The upright takeoff has two green irises separated
            // by a narrow bridge. Count the two sides separately.
            if (x >= 268 && x <= 293 && p.y > 48 && p.y < 190 &&
                p.y > p.x + 5 && p.y > p.z + 3)
                irises += x < 279 ? 1 : x > 283 ? 65536 : 0;
            int rg = p.x + p.y;
            if (p.x >= 207 && p.x <= 249 && p.y >= 210 && p.z >= 190 && p.z <= 207 &&
                p.y >= p.z + 10 && p.x >= p.z + 10 && p.x <= p.z + 51 &&
                rg >= 448 && rg <= 475) {
                tinted++;
                tx += x;
            }
            mint_pixels += mint(p);
        }
        if (p.x >= 166 && p.x <= 174 && p.y >= 129 && p.y <= 135 && p.z >= 106 && p.z <= 112) {
            back++;
            sum += x;
        }
        cyan += p.y >= 211 && p.z > 226 && p.z > p.x + 70;
    }

    // Match the serial order: a valid centered group always wins. For
    // equal scores prefer the smallest shift, checking left before right.
    const int dx = (lane + 1) / 2;
    const int x = 286 + ((lane & 1) ? -dx : dx);
    const int score = lane < 31 ? healing_group(v, x, y) : 0;
    const int priority = (score << 5) + (31 - lane) + (lane == 0 && score ? 1024 : 0);
    const int best = __reduce_max_sync(0xffffffff, priority);
    const int winner = 31 - (best & 31);
    const int cx = __shfl_sync(0xffffffff, x, winner);
    const int strength = __shfl_sync(0xffffffff, score, winner);
    PoseRow row;
    row.face = __reduce_add_sync(0xffffffff, n);
    row.face_x = __reduce_add_sync(0xffffffff, sx);
    row.cyan = __reduce_add_sync(0xffffffff, cyan);
    row.hair = __reduce_add_sync(0xffffffff, back);
    row.hair_x = __reduce_add_sync(0xffffffff, sum);
    row.skin = __reduce_add_sync(0xffffffff, tinted);
    row.skin_x = __reduce_add_sync(0xffffffff, tx);
    row.green = __reduce_add_sync(0xffffffff, mint_pixels);
    row.eyes = __reduce_add_sync(0xffffffff, irises);
    if (lane == 0) {
        row.ears = y >= 350 && y <= 440 ? ear_pair(v, y) : 0;
        row.healing_x = cx;
        row.healing = strength;
        rows[blockIdx.y * POSE_ROWS + i] = row;
    }
}

// The low bits break equal scores in favor of the first row.
__device__ int row_key(int score, int row) {
    return (score << 10) | (1023 - row);
}
__device__ int peak_row(int key) {
    return 1023 - (__reduce_max_sync(0xffffffff, key) & 1023);
}
