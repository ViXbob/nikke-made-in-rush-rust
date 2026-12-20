// Reference pixels are relative to the center of the calibrated game window.
// The playfield stays centered as the width of the side margins changes.
struct View {
    const uchar4* pixels;
    int w, h;
    __device__ uchar4 operator()(int x, int y) const {
        int u = (w * 370 + (x - 480) * h + 370) / 740;
        int v = (y * h + 370) / 740;
        if ((unsigned)u >= w || (unsigned)v >= h) return {};
        return pixels[v * w + u];
    }
};

__device__ void add(Scene* s, int kind, int l, int t, int r, int b, int quality) {
    int i = atomicAdd(&s->count, 1);
    if (i < 128) {
        s->marks[i] = {kind, max(l, LEFT), t, min(r, RIGHT), b, min(100, quality)};
    } else {
        atomicAdd(&s->overflow, 1);
    }
}

#include "hud.cuh"

// Classify the colored interiors rather than the black outlines, which
// often touch the rope, the character or an adjacent collectible.
__device__ int pigment(uchar4 p) {
    int r = p.x, g = p.y, b = p.z;
    if (r > 130 && g > 80 && r > g + 10 && g > b + 42 && 2 * g >= r && 5 * b < 3 * g) return GOLD;
    if (r > 65 && g > 86 && b > 88 && b + 6 >= r && g >= r + 4 && b <= g + 30 && r + 58 >= g) return SILVER;
    if (b > 170 && g >= 45 && b > g + 60 && r < 130) return FRAGMENT;
    if (b > 100 && r > 46 && 2 * g < r && b > r + 25) return SHIELD;
    if (r > 171 && g < 45 && b < 42) return MAGNET;
    // Green outline around the chocolate bar. Its red wrapper is checked below.
    if (r < 53 && g > 85 && b > 30 && 2 * b > g - 48 && 2 * b < g + 30) return CHOCOLATE;
    if (r >= 53 && r <= 65 && g >= 58 && g <= 68 && b >= 97 && b <= 112) return HOOK;
    return 0;
}

extern "C" __global__ void classify(const uchar4* pixels, int w, int h, Scene* s, Cell* cells) {
    cells += blockIdx.y * CELLS;
    s += blockIdx.y;
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= CELLS) return;
    View v{frame_pixels(pixels, w, h), w, h};
    int x = LEFT + i % WIDTH, y = TOP + i / WIDTH;
    int kind = s->fragments < 0 ? 0 : pigment(v(x, y));
    cells[i] = {kind, i, 0, RIGHT, BOTTOM, 0, 0};
}

// Concurrent union-find. Links always decrease, even when two blocks
// discover the same boundary at the same time.
__device__ int root(Cell* cells, int i) {
    for (;;) {
        int p = atomicAdd(&cells[i].parent, 0);
        if (p == i) return i;
        int g = atomicAdd(&cells[p].parent, 0);
        atomicMin(&cells[i].parent, g);
        i = g;
    }
}
__device__ void join(Cell* cells, int a, int b) {
    if (cells[a].kind != cells[b].kind) return;
    for (;;) {
        a = root(cells, a);
        b = root(cells, b);
        if (a == b) return;
        int hi = max(a, b);
        if (atomicCAS(&cells[hi].parent, hi, min(a, b)) == hi) return;
    }
}
extern "C" __global__ void link_cells(Cell* cells) {
    cells += blockIdx.y * CELLS;
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= CELLS || !cells[i].kind) return;
    int x = i % WIDTH;
    if (x) join(cells, i, i - 1);
    if (i >= WIDTH) {
        join(cells, i, i - WIDTH);
        if (x && cells[i - 1].kind != cells[i].kind) join(cells, i, i - WIDTH - 1);
        if (x + 1 < WIDTH && cells[i + 1].kind != cells[i].kind) join(cells, i, i - WIDTH + 1);
    }
}
extern "C" __global__ void component_bounds(Cell* cells) {
    cells += blockIdx.y * CELLS;
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= CELLS || !cells[i].kind) return;
    int j = i;
    while (cells[j].parent != j)
        j = cells[j].parent;
    Cell& box = cells[j];
    int x = LEFT + i % WIDTH, y = TOP + i / WIDTH;
    atomicMin(&box.l, x);
    atomicMax(&box.r, x);
    atomicMin(&box.t, y);
    atomicMax(&box.b, y);
    atomicAdd(&box.count, 1);
}

__device__ bool ink(uchar4 p) {
    return p.x < 37 && p.y < 34 && p.z < 40;
}

// A sparse annular template rejects the gold scenery and bright particle trails.
__device__ int rim(View v, int x, int y) {
    int hits = 0;
    for (int k = 0; k < 8; ++k) {
        int dx = (k % 4 == 0 ? 0 : (k < 4 ? 1 : -1));
        int dy = (k % 4 == 2 ? 0 : (k >= 2 && k <= 5 ? 1 : -1));
        int r = (dx && dy) ? 12 : 17;
        hits += ink(v(x + dx * r, y + dy * r)) || ink(v(x + dx * (r + 1), y + dy * (r + 1)));
    }
    return hits;
}
extern "C" __global__ void pickups(const uchar4* pixels, int w, int h, Scene* s, Cell* cells) {
    cells += blockIdx.y * CELLS;
    s += blockIdx.y;
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= CELLS || cells[i].count < 95) return;
    View v{frame_pixels(pixels, w, h), w, h};
    Cell c = cells[i];
    int x = (c.l + c.r + 1) / 2, y = (c.t + c.b + 1) / 2;
    int width = c.r - c.l + 1, height = c.b - c.t + 1;
    if (c.kind == GOLD || c.kind == SILVER) {
        if (width < 24 || width > 34 || height < 24 || height > 34 || c.count < 390) return;
        int hits = rim(v, x, y);
        if (hits >= 5) add(s, c.kind, x - 17, y - 17, x + 18, y + 18, hits * 7 + c.count / 16);
    } else if (c.kind == FRAGMENT) {
        if (c.count >= 165 && c.count <= 430 && width >= 15 && width <= 26 && height >= 18 && height <= 31 &&
            y < 555)
            add(s, FRAGMENT, x - 15, y - 18, x + 16, y + 19, c.count * 100 / 255);
    } else if (c.kind == SHIELD) {
        if (c.count >= 156 && width >= 18 && width <= 31 && height >= 20 && height <= 32)
            add(s, SHIELD, x - 18, y - 19, x + 19, y + 19, c.count * 100 / 228);
    } else if (c.kind == MAGNET) {
        // The magnet has a scarlet right arm and a blue left arm.
        int blue = 0;
        for (int j = -9; j <= 4; j += 2)
            for (int k = -20; k <= -5; k += 2)
                blue += pigment(v(x + k, y + j)) == FRAGMENT;
        if (width <= 18 && height >= 14 && height <= 27 && blue >= 11)
            add(s, MAGNET, x - 24, y - 17, x + 12, y + 19, 55 + blue * 2);
    } else if (c.kind == CHOCOLATE && width >= 34 && width <= 46 && height >= 31 && height <= 43) {
        int wrapper = 0;
        for (int j = 0; j <= 11; ++j)
            for (int k = -16; k <= -4; ++k)
                wrapper += pigment(v(x + k, y + j)) == MAGNET;
        if (wrapper >= 12)
            add(s, CHOCOLATE, x - 20, y - 19, x + 21, y + 20, 50 + wrapper);
    } else if (c.kind == HOOK && width >= 16 && width <= 34 && height >= 14 && height <= 33) {
        // Use the same component and center from launch through settling.
        // Reject solid blotches and sparse rings, including tinted pickups.
        int area = width * height;
        if (c.count > 565 || c.count * 10 > area * 9 || c.count * 10 < area * 4) return;
        // The lamp can hide part of a settled hook. In flight a Rush
        // streak can mask half of the body while preserving its width.
        // Both flight silhouettes still need the measured dark rim.
        bool at_lamp = c.t <= 289 && c.b >= 288;
        bool complete = width >= 21 && height >= 18 && c.count >= 290;
        bool streak = s->rush > 0 && width >= 27 && c.count >= 236;
        if (!at_lamp && ((!complete && !streak) || rim(v, x, y) < 4)) return;
        add(s, HOOK, x - 17, y - 16, x + 18, y + 17, 45 + c.count / 9);
    }
}

#include "pose.cuh"

// Three independent blocks evaluate the floor, the ceiling and Ade. All
// threads in a block take the same branch around synchronization points.
extern "C" __global__ void landmarks(const uchar4* pixels, int w, int h, Scene* s, const PoseRow* rows) {
    s += blockIdx.y;
    rows += blockIdx.y * POSE_ROWS;
    if (s->fragments < 0) return;
    View v{frame_pixels(pixels, w, h), w, h};
    int tid = threadIdx.x;
    __shared__ int a[WIDTH], b[WIDTH], c[WIDTH], d[WIDTH];
    if (blockIdx.x == 0) {
        for (int i = tid; i < WIDTH; i += blockDim.x) {
            int x = i + LEFT;
            uchar4 lip = v(x, 597), red = v(x, 594), trim = v(x, 604), base = v(x, 610);
            uchar4 border = v(x, 625);
            bool rim = lip.x >= 140 && lip.y >= 95 && lip.y > red.y + 37 && lip.y > trim.y + 40 &&
                       red.x > red.y + 39 && base.x < 161 && red.y < 148 && border.x < 100;
            // The lower ledge stays visible during the yellow jump spark.
            bool ledge = base.x >= 46 && base.x <= 56 && base.y >= 26 && base.y <= 35 && trim.x > 60 &&
                         trim.x < 80 && border.x <= 12 && border.y < 9;
            // The animated Rush sheen can lift both the trim and the rim.
            // Retain the span only where both gold bands still have contrast.
            bool sheen = lip.y > 175 && lip.y > trim.y + 45 && v(x, 582).y > 155 &&
                         v(x, 582).y > v(x, 586).y + 33 && base.x < 159;
            a[i] = rim || ledge || sheen;
            // Gaps require positive evidence for the exposed dark background.
            // A missing rim alone can be a shield or the Rush wipe.
            b[i] = lip.x > 6 && lip.x < 41 && lip.y < 29 && trim.x < 34 && base.x < 30 && base.y < 23;
            int green = 0, saturated = 0;
            for (int y = 559; y < 573; ++y) {
                uchar4 p = v(x, y);
                bool beam = p.y > 111 && p.y > p.x + 43 && p.y > p.z + 55;
                green += beam;
                saturated += beam && p.y >= p.z + 95;
            }
            // Chocolate healing is pale green. Keep the pale edges of a
            // beam, but require a saturated core somewhere in the same span.
            c[i] = green < 5 ? 0 : saturated >= 3 ? 2 : 1;
            // Both kinds of small obstacle stand on a broad black foot.
            // A laser post ends above it. Coins do not reach this low.
            int dark = 0;
            for (int y = 590; y <= 593; ++y) dark += ink(v(x, y));
            d[i] = dark >= 2;
        }
        __syncthreads();
        if (tid == 3) {
            int start = -1;
            for (int i = 0; i <= WIDTH; ++i) {
                if (i < WIDTH && d[i]) {
                    if (start < 0) start = i;
                    continue;
                }
                if (start < 0) continue;
                int width = i - start, mid = (start + i) / 2;
                start = -1;
                if (width >= 115 && width <= 122) {
                    // Three 41 px feet separated by one 38 px coin step.
                    // Require a visible platform at the edge of the group.
                    if (!a[max(0, i - width - 3)] && !a[min(i + 3, WIDTH - 1)]) continue;
                    int x = mid + LEFT;
                    int score = min(rabbit_outline(v, x - 38), rabbit_outline(v, x));
                    score = min(score, rabbit_outline(v, x + 38));
                    if (score >= 15) {
                        for (int dx = -38; dx <= 38; dx += 38)
                            add(s, OBSTACLE, x + dx - 22, 510, x + dx + 23, 596, 50 + score);
                    }
                    continue;
                }
                if (width < 29 || width > 46 || !a[mid]) continue;
                // The rabbit outline rises well above the tablecloth.
                // Require a substantial red silhouette, even over dark scenery.
                int high = 0, low = 0;
                int x = mid + LEFT;
                for (int u = max(LEFT, x - 22); u <= min(RIGHT - 1, x + 22); u += 2) {
                    for (int y = 510; y < 579; y += 2) {
                        uchar4 p = v(u, y);
                        if (p.x >= 145 && p.y < 44 && p.z < 53) {
                            if (y < 551) ++high;
                            else ++low;
                        }
                    }
                }
                if (high >= 19 || low >= 35)
                    add(s, OBSTACLE, x - 22, high >= 19 ? 510 : 553, x + 23, 596,
                        50 + max(high, low));
            }
            return;
        }
        if (tid >= 3) return;
        int* mask = tid == 0 ? a : tid == 1 ? b : c;
        int last = -99, start = -1, support = 0, core = 0;
        for (int i = 0; i <= WIDTH; ++i) {
            bool hit = i < WIDTH && mask[i];
            if (start != -1 && (i == WIDTH || i - last > (tid == 0 ? 24 : 5))) {
                int size = last - start + 1;
                if (support >= 10 && support * 2 >= size && (tid != 2 || core >= 6)) {
                    int quality = 100 * support / size;
                    if (tid == 2)
                        add(s, LASER, start + LEFT - 3, 553, last + LEFT + 4, 587, quality);
                    else
                        add(s, tid == 0 ? FLOOR : GAP, start + LEFT, 582, last + LEFT + 1, 600, quality);
                }
                start = -1;
                support = core = 0;
            }
            if (hit) {
                if (start < 0) start = i;
                last = i;
                ++support;
                core += mask[i] == 2;
            }
        }
    } else if (blockIdx.x == 1) {
        // The chandelier's gold chain is centered between two heavy black
        // outlines. Require the bright lamps below to reject hanging coins.
        for (int i = tid; i < WIDTH; i += blockDim.x) {
            int x = LEFT + i, chain = 0, lights = 0;
            for (int y = 213; y <= 239; y += 2) {
                uchar4 p = v(x, y);
                chain += (p.x > 80 && p.y > 35 && p.x > p.z + 54 && p.z < 48) && ink(v(x - 4, y)) &&
                         ink(v(x + 4, y));
            }
            for (int dx = -60; dx <= 60; dx += 30) {
                if (x + dx < LEFT || x + dx >= RIGHT) continue;
                for (int y = 283; y <= 297; y += 7) {
                    uchar4 p = v(x + dx, y);
                    lights += p.x > 187 && p.y > 143 && p.x > p.z + 25;
                }
            }
            int divider = 0;
            if (chain >= 5 && lights >= 3) {
                // Gaps between two columns of coins can match the chain.
                // Require a long vertical edge on a central lamp as well.
                for (int side = -1; side <= 1; side += 2)
                    for (int dx = 13; dx <= 17; ++dx) {
                        int u = x + side * dx, dark = 0;
                        if (u < LEFT || u >= RIGHT) continue;
                        for (int y = 267; y < 303; y += 2)
                            dark += ink(v(u, y));
                        divider = max(divider, dark);
                    }
            }
            a[i] = divider >= 5 ? chain * 6 + lights * 3 : 0;
        }
        __syncthreads();
        for (int i = tid; i < WIDTH; i += blockDim.x) {
            if (!a[i]) continue;
            bool peak = true;
            for (int j = max(0, i - 38); j <= min(WIDTH - 1, i + 38); ++j)
                if (a[j] > a[i] || (a[j] == a[i] && j < i)) peak = false;
            if (peak) add(s, ANCHOR, LEFT + i - 5, 282, LEFT + i + 6, 293, a[i]);
        }
    } else {
        // Face colors stay stable as Ade rotates. Accumulate a vertical
        // profile, then refine the dominant band with its pixel centroid.
        __shared__ int hair[WIDTH], hx[WIDTH], healing[WIDTH], healing_x[WIDTH];
        __shared__ int skin[WIDTH], skin_x[WIDTH], green[WIDTH];
        __shared__ int eyes[WIDTH], ears[WIDTH];
        for (int i = tid; i < POSE_ROWS; i += blockDim.x) {
            const PoseRow row = rows[i];
            a[i] = row.face;
            b[i] = row.face_x;
            c[i] = row.cyan;
            hair[i] = row.hair;
            hx[i] = row.hair_x;
            skin[i] = row.skin;
            skin_x[i] = row.skin_x;
            green[i] = row.green;
            eyes[i] = row.eyes;
            ears[i] = row.ears;
            healing[i] = row.healing;
            healing_x[i] = row.healing_x;
        }
        __syncthreads();
        for (int i = tid; i < BOTTOM - TOP; i += blockDim.x) {
            int n = 0, back = 0;
            for (int j = max(0, i - 12); j <= min(i + 12, BOTTOM - TOP - 1); ++j) {
                n += a[j];
                back += hair[j];
            }
            d[i] = (back << 16) | n;
        }
        __syncthreads();
        if (tid >= 32) return;
        int face_key = 0, back_key = 0, glow_key = 0, ear_key = 0, mint_pixels = 0;
        for (int i = tid; i < POSE_ROWS; i += 32) {
            face_key = max(face_key, row_key(d[i] & 65535, i));
            back_key = max(back_key, row_key(d[i] >> 16, i));
            int glow_score = healing[i] + (healing[i] && healing_x[i] == 286 ? 32 : 0);
            glow_key = max(glow_key, row_key(glow_score, i));
            ear_key = max(ear_key, row_key(ears[i], i));
            mint_pixels += green[i];
        }
        int peak = peak_row(face_key), back = peak_row(back_key);
        int glow = peak_row(glow_key), pair = peak_row(ear_key);
        mint_pixels = __reduce_add_sync(0xffffffff, mint_pixels);
        if (tid == 0 && healing[glow]) {
            int y = TOP + glow;
            int x = healing_x[glow];
            add(s, HEALING, x - 33, y - 54, x + 34, y + 11, 100 * healing[glow] / 27);
        }
        // The glow can begin before two complete crosses appear. Require
        // a compact face and matching tinted costume pixels in both cases.
        if (mint_pixels >= 40 && s->rush < 0 && s->hp > 0) {
            int key = 0;
            for (int i = tid; i < POSE_ROWS; i += 32) {
                if (healing[glow] && abs(i - 12 - glow) > 60) continue;
                int count = 0;
                for (int j = max(0, i - 24); j <= i; ++j) count += skin[j];
                key = max(key, row_key(count, i));
            }
            key = __reduce_max_sync(0xffffffff, key);
            int best = key >> 10, center = 1023 - (key & 1023) - 12;
            if (best >= 60 && best <= 250 && center >= 12) {
                int sum_x = 0, sum_y = 0;
                for (int j = center - 12; j <= center + 12; ++j) {
                    sum_x += skin_x[j];
                    sum_y += (TOP + j) * skin[j];
                }
                int x = sum_x / best, y = sum_y / best;
                // Only the upright pose can supply a ground contact.
                bool upright = best <= 235 && mint_pixels >= 64 && x >= 287 && x <= 315 &&
                               y >= 395 && y <= 555;
                // During the opening flash a rotating face is visible
                // above the lowest cross. Once the glow fills the sprite
                // or rises past the face, rely on hook and cross tracking.
                bool rotating = best >= 75 && mint_pixels <= 360 && (!healing[glow] || y < TOP + glow) &&
                                x >= 260 && x <= 310 && y >= 305 && y <= 475;
                if (upright) {
                    if (add_pose(v, s, c, y - TOP, x, y, min(90, best * 100 / 126), Pose::Healing))
                        return;
                } else if (rotating && add_pose(v, s, c, y - TOP, x, y, 75, Pose::Rotating))
                    return;
            }
        }
        int n = d[peak] & 65535;
        bool turned = n < 49 && (d[back] >> 16) > 245;
        if (turned) {
            peak = back;
            n = d[peak] >> 16;
        }
        if (n < 49 && s->hp > 0 && s->rush < 0 && mint_pixels < 40) {
            if (ears[pair] >= 12) {
                // The face is 42 px below the left ear. Never infer
                // ground contact through the bright pickup trail.
                int y = TOP + pair + 42;
                if (tid == 0) add(s, PLAYER, 273, y - 22, 318, y + 23, 70);
                return;
            }
            int sum = 0, best = 0, row = 0;
            // Stop above the standing face band. A faint pose at the
            // platform cannot establish a takeoff or floor contact.
            for (int j = 460; j <= 525; ++j) {
                sum += eyes[j - TOP];
                if (j >= 471) sum -= eyes[j - TOP - 11];
                int l = sum & 65535, r = sum >> 16;
                if (min(l, r) >= 32 && max(l, r) <= 72 && l + r > best) {
                    best = l + r;
                    row = j - 5;
                }
            }
            if (best) add_pose(v, s, c, row - TOP, 281, row + 4, 75, Pose::Blink);
            return;
        }
        if (n < 49 || n > (turned ? 610 : 235)) return;
        int sx = 0, sy = 0;
        for (int j = max(0, peak - 12); j <= min(peak + 12, BOTTOM - TOP - 1); ++j) {
            sx += turned ? hx[j] : b[j];
            sy += (j + TOP) * (turned ? hair[j] : a[j]);
        }
        int x = sx / n, y = sy / n;
        int q = turned ? 75 : min(100, n * 100 / 126);
        add_pose(v, s, c, peak, x, y, q, Pose::Normal);
    }
}
