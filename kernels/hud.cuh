// The two counters use dark numerals on white. The inclined distance
// display has larger white numerals and a trailing M. Each prototype
// is a normalized 6 x 10 binary mask, indexed by digit then raster variant.
__device__ __constant__ unsigned long long digits[2][10][4] = {
    {{0xf9b65b6d3cf3fde, 0x79f4d2492492f9e, 0x79f6db4f3cf7fde, 0xf9fcf3df7db6fbe},
     {0xfde71c71c71cf8e, 0xfdf79e7befbef8e, 0xfdf3cf79e79e7de, 0xffefbef3cf3cf82},
     {0x78f0c33fcc30f9e, 0x79f18639c410f9e, 0x79f0c339ec30f80, 0x63e0c339ec30f8e},
     {0x61f61879e630f8e, 0x61f6387dee38fce, 0xfffe387ffe38fc1, 0x63fe38fffe30fce},
     {0xc18fdb6de7bce08, 0x618fdb6da79e718, 0x830ffbcb6dbce38, 0x418fdf6de79e738},
     {0x61fe38fff1c7fcf, 0xfbfe38f1f1c7fff, 0xf9f430f9f186f9e, 0xe3ee38fbf1c7fc6},
     {0xfb3c73cff0c3fde, 0xe3fc73cff0c3fce, 0xfbfcf3cff0c3ffe, 0x63e6f3fff1c6786},
     {0x1c71c630c618fff, 0x1c718631c638fc7, 0x1c718630c618fbf, 0x1c718630c618f3f},
     {0xf9b4d379e492f9e, 0x61f6fb7decf3f8e, 0x63ecf37dedb6f8e, 0xfbfcf3ffedb6f9e},
     {0x71e6187fbcf2f9e, 0x71fe38ff1cf3fff, 0x61f6187db6dbfde, 0xf9e410ff7db6fbe}},
    {{0xff3cf3cf3cf3fff, 0, 0, 0},
     {0xffe38e38e38e3ce, 0xffff3cf3cf3cfff, 0xfffffffffffffff, 0},
     {0xfc30c37fec30fff, 0x7c70c739ce38fdf, 0xfcf0cf7fcc30fff, 0xfc70c77bcc30fbe},
     {0xffcc30ffec30fff, 0xffcc3cffec30fff, 0xffcf3c7fff3cfff, 0x7fcf3c7dff3c7df},
     {0x618fd965b6de79c, 0x618fdb6de79c718, 0xc38ff3db6f3ce38, 0x638fdb79e79c618},
     {0xff0c30fff0c3fff, 0xffcc30fff0c3fdf, 0xff8e38f9f0c37df, 0xffcc30fff0c3fff},
     {0x7ffcf3fdf1c37de, 0xff3cf3cff0c3fdf, 0xff7cf3dff1c3ffe, 0xff7cf3dff0c3fff},
     {0x3cf39e71c730fff, 0x3ce39e71cf30fff, 0x1c79aeb0c3187df, 0x18618c31c718fff},
     {0xffbcf3fdfcf3fdf, 0xfffefbfdeefbfde, 0xff7cf3fffcf3fff, 0xfffcf37decf3fde},
     {0xff8e3fffbefbfff, 0xfb0c3fff3cf3fff, 0x7b8e3effbefbfde, 0xff8c3fff3cf3fff}}};
__device__ int number(const unsigned* cols, int length, bool metres) {
    int count = 0, result = 0, run = 0;
    for (int i = 0; i <= length; ++i) {
        bool occupied = i < length && __popc(cols[i]) > (metres ? 0 : 1);
        if (occupied && (!metres || !run || (cols[i - 1] & cols[i]))) {
            ++run;
            continue;
        }
        int start = i - run;
        run = occupied;
        if (metres && start >= 36) break;
        while (start < i) {
            int width = i - start;
            // A shared anti-aliased column can join neighboring glyphs.
            if (width > (metres ? 10 : 7)) {
                width /= 2;
                // A narrow 1 next to a 4 can share a column boundary.
                // Split at the break between the foot and the diagonal
                // so the leading digit still fits the four-column font.
                if (!metres && width == 5 && !(cols[start + 3] & cols[start + 4]))
                    --width;
            }
            unsigned rows = 0;
            int area = 0;
            for (int j = start; j < start + width; ++j) {
                rows |= cols[j];
                area += __popc(cols[j]);
            }
            int top = __ffs(rows) - 1, height = 32 - __clz(rows) - top;
            if (height < (metres ? 13 : 9) || width < 2 || ++count > 5) return -1;
            unsigned long long mask = 0;
            for (int j = 0; j < 10; ++j) {
                int y = top + (2 * j + 1) * height / 20;
                for (int k = 0; k < 6; ++k)
                    if ((cols[start + (2 * k + 1) * width / 12] >> y) & 1) mask |= 1ull << (6 * j + k);
            }
            int best = 20, digit = -1;
            for (int d = 0; d < 10; ++d) {
                if (d == 1 && width > (metres ? 6 : 4)) continue;
                for (int k = 0; k < 4; ++k) {
                    auto ref = digits[!metres][d][k];
                    int err = __popcll(ref ^ mask);
                    if (ref && err < best) {
                        best = err;
                        digit = d;
                    }
                }
            }
            // A one-pixel displacement can change many bits in the small
            // font. Resolve the similar looped digits using the open side
            // and the presence of a center crossbar in the original mask.
            unsigned mid = ((1u << (height * 3 / 5)) - 1) ^ ((1u << (height * 2 / 5)) - 1);
            unsigned upper = ((1u << (height * 4 / 10)) - 1) ^ ((1u << (height * 2 / 10)) - 1);
            unsigned lower = ((1u << (height * 8 / 10)) - 1) ^ ((1u << (height * 6 / 10)) - 1);
            int ur = 0, ul = 0, ll = 0, lr = 0;
            for (int j = 0; j < width / 2; ++j) {
                unsigned a = cols[start + j] >> top, b = cols[start + width - 1 - j] >> top;
                ul += __popc(a & upper);
                ur += __popc(b & upper);
                ll += __popc(a & lower);
                lr += __popc(b & lower);
            }
            bool cross = (cols[start + width / 2] >> top) & mid;
            if (metres && width <= 6 && area < 72)
                digit = 1;
            else if (metres && area < 71)
                digit = 7;
            else if (metres && ul <= 2 && ur >= 6 && digit != 4)
                digit = ll < 5 ? 3 : 2;
            else if (metres && ul >= 6 && ur <= 4 && lr >= 6)
                digit = ll < 5 ? 5 : 6;
            else if (metres && ur >= 6 && lr >= 6 && area >= 100)
                digit = ll <= 6 ? 9 : (cross ? 8 : 0);
            else if (!metres) {
                // A six-column 0 can have a three-column right stem. An
                // 8 must bridge both center columns on the same row.
                if (digit == 8 || digit == 0) {
                    unsigned bridge = cols[start + (width - 1) / 2] & cols[start + width / 2];
                    digit = ((bridge >> top) & mid) ? 8 : 0;
                } else if (digit == 1 && width == 4) {
                    // A narrow 3 spans the full width at its waist. Both
                    // bowls open to the left of the right-hand stem.
                    unsigned left = cols[start], right = cols[start + 3];
                    unsigned open = (right & ~left) >> top;
                    unsigned waist = left & cols[start + 1] & cols[start + 2] & right;
                    if (((waist >> top) & mid) && (open & upper) && (open & lower))
                        digit = 3;
                } else if (digit == 3 && width == 5) {
                    // A wide foot can make a 1 look like a 3 after
                    // resampling. Its centered stem has no side strokes.
                    unsigned band = upper | mid | lower;
                    unsigned stem = (cols[start + 1] & cols[start + 2] & cols[start + 3]) >> top;
                    unsigned sides = (cols[start] | cols[start + 4]) >> top;
                    if ((stem & band) == band && !(sides & band)) digit = 1;
                } else if (digit == 6 && width == 7) {
                    // A 6 is open at the upper right. An 8 has two
                    // continuous sides and an opening above and below the waist.
                    unsigned band = upper | mid | lower;
                    unsigned center = cols[start + 3] >> top;
                    unsigned sides = (cols[start + 1] & cols[start + 5]) >> top;
                    if ((sides & band) == band && (center & mid) &&
                        (center & upper) != upper && (center & lower) != lower)
                        digit = 8;
                }
            }
            if (digit < 0) return -1;
            result = result * 10 + digit;
            start += width;
        }
    }
    return count ? result : -1;
}

// On the results card the final score uses slanted, gold seven-segment
// digits. Undo the shear before projecting the lit columns. This reads
// the rendered total directly, independently of the in-game counters.
__device__ int read_total(const unsigned* cols) {
    constexpr int patterns[10] = {0x3f, 0x06, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 0x07, 0x7f, 0x6f};
    int run = 0, total = 0, count = 0;
    for (int i = 0; i <= 184; ++i) {
        if (i < 184 && __popc(cols[i]) >= 2) {
            ++run;
            continue;
        }
        if (run < 3) {
            run = 0;
            continue;
        }
        if (run > 23 || ++count > 7) return -1;
        int mid = i - (run + 1) / 2;
        int digit = -1;
        if (run <= 9) {
            if (__popc(cols[mid]) >= 13) digit = 1;
            // A slanted 1 can put the midpoint in its short flag, one
            // column left of the stem. Require the top-left flag AND two
            // adjacent solid stem columns through rows 4..16. A narrow
            // fragment, stripe or broken stroke cannot substitute for it.
            else if (run >= 6) {
                unsigned a = cols[i - run], b = cols[i - run + 1];
                constexpr unsigned flag = 0xfu, stem = 0x1fff0u;
                if (__popc(a & b & flag) >= 2 && !((a | b) & ~flag) &&
                    (cols[mid + 1] & cols[mid + 2] & stem) == stem)
                    digit = 1;
            }
        } else if (run >= 16) {
            int bits = 0;
            const int dx[7] = {0, 8, 8, 0, -8, -8, 0};
            const int dy[7] = {1, 5, 14, 18, 14, 5, 9};
            for (int k = 0; k < 7; ++k) {
                int x = mid + dx[k], hits = 0;
                for (int u = max(i - run, x - 2); u <= min(i - 1, x + 2); ++u)
                    hits += __popc((cols[u] >> (dy[k] - 1)) & 7u);
                if (hits >= 5) bits |= 1 << k;
            }
            for (int d = 0; d < 10; ++d)
                if (bits == patterns[d]) digit = d;
        }
        if (digit < 0) return -1;
        total = total * 10 + digit;
        run = 0;
    }
    return count ? total : -1;
}

// NEW RECORD covers the normal white patch below the score. Check
// separated parts of both words for warm letters and their black outline.
// The panel, score digits and training controls are checked independently.
__device__ bool record_banner(View v) {
    if (v(434, 548).z <= 205 || v(525, 548).z <= 205) return false;
    const int starts[] = {446, 474, 496};
    for (int start : starts) {
        int gold = 0, ink = 0;
        for (int x = start; x < start + 16; x += 2) {
            for (int y = 543; y <= 551; y += 2) {
                uchar4 p = v(x, y);
                gold += p.x > 170 && p.y > 80 && p.z < 115 && p.x > p.z + 90;
                ink += p.x < 80 && p.y < 80 && p.z < 80;
            }
        }
        if (gold < 8 || ink < 7) return false;
    }
    return true;
}

// The training card has a black 训练结果 title, a grey 返回 button
// and a white 重新开始 label on the orange button at (552, 657).
// Check the letter strokes as well as the colours before allowing a click.
__device__ bool training_restart(View v) {
    int title = 0, label = 0;
    for (int y = 102; y <= 110; y += 4) {
        title += v(447, y).z > 200;
        title += v(451, y).z > 200;
        title += v(456, y).z > 200;
        title += v(459, y).z > 200;
        title += v(465, y).z > 200;
        title += v(473, y).z > 200;
        if (v(439, y).z > 40 || v(520, y).z > 40) return false;
    }
    for (int y = 647; y <= 667; y += 5) {
        for (int x = 498; x <= 608; x += 110) {
            uchar4 p = v(x, y), grey = v(x - 150, y);
            if (p.x < 235 || p.y < 95 || p.y > 155 || p.z > 45 ||
                grey.x < 35 || grey.x > 68 || grey.y < 35 || grey.y > 68 ||
                grey.z < 35 || grey.z > 68) return false;
        }
    }
    for (int x = 528; x <= 577; ++x)
        for (int y = 652; y <= 662; ++y)
            label += v(x, y).z > 205;
    return title >= 16 && label >= 115 && label <= 300;
}

// A 2669 x 2059 capture shifts the 状态设置 heading down one row.
// All heading samples must agree on the same offset.
__device__ bool settings_heading(View v, int dy) {
    return v(323, 72 + dy).x <= 40 && v(402, 72 + dy).x <= 40 && v(375, 75 + dy).x <= 40 &&
           v(330, 73 + dy).z >= 210 && v(336, 73 + dy).z >= 210 && v(350, 75 + dy).z >= 210 &&
           v(367, 75 + dy).z >= 210 && v(380, 75 + dy).z >= 210 && v(388, 75 + dy).z >= 210;
}

// The plus/minus buttons are landmarks only. Never target them.
__device__ bool settings_start(View v) {
    if (!settings_heading(v, 0) && !settings_heading(v, 1)) return false;
    if (v(419, 115).z < 210 || v(424, 149).z < 210 || v(434, 182).z < 210 ||
        v(470, 118).z < 210 || v(477, 147).z < 210 || v(487, 172).z < 210) return false;
    const int white[] = {420, 440, 447, 455, 475, 501, 513, 534, 540, 547, 553};
    for (int i = 0; i < 11; ++i)
        if (v(white[i], 670).z < 215) return false;
    for (int x = 396; x <= 562; x += 166) {
        uchar4 gold = v(x, 684);
        if (gold.x < 222 || gold.y < 145 || gold.z > 125) return false;
    }
    return v(407, 684).x < 45 && v(475, 684).x < 45 && v(526, 684).x < 45 &&
           v(420, 684).z > 215 && v(485, 684).z > 215 && v(540, 684).z > 215;
}

// The 暂停 panel has a close X above Quick Finish and Restart. Verify
// the X, title and both button backgrounds before offering Resume.
__device__ bool pause_panel(View v) {
    if (v(644, 273).z < 210 || v(638, 267).z < 210 || v(652, 267).z < 210 ||
        v(636, 279).z < 210 || v(648, 280).z < 210 ||
        v(633, 273).z > 65 || v(655, 273).z > 65 ||
        v(643, 265).z > 65 || v(642, 282).z > 65) return false;
    if (v(451, 275).x > 40 || v(521, 275).x > 40 || v(480, 323).z < 210) return false;
    for (int y = 432; y <= 442; y += 5) {
        for (int dx = 0; dx <= 94; dx += 94) {
            uchar4 grey = v(354 + dx, y), orange = v(509 + dx, y);
            if (grey.x < 35 || grey.x > 68 || grey.y < 35 || grey.y > 68 ||
                grey.z < 35 || grey.z > 68 || orange.x < 235 ||
                orange.y < 95 || orange.y > 155 || orange.z > 45) return false;
        }
    }
    int title = 0;
    for (int y = 266; y <= 282; ++y)
        for (int x = 470; x <= 505; ++x)
            title += v(x, y).z > 205;
    return title >= 145 && title <= 280;
}

// IDs match src/vision.rs. The title uses a different START button.
__device__ int event_menu(View v) {
    if (v.w != 960 || v.h != 740) return 0;
    if (pause_panel(v)) return 3;
    if (settings_start(v)) return 2;
    // Require the upper-right logo and the gold strokes and dark gaps of START.
    if (v(658, 106).z < 215 || v(685, 110).z < 215 || v(734, 110).z < 215 ||
        v(707, 106).x > 45 || v(719, 110).x > 45 || v(786, 106).z < 190) return 0;
    const int strokes[] = {414, 432, 442, 480, 520, 530, 552, 561, 571};
    const int lower[] = {404, 414, 442, 463, 480, 497, 508, 530, 561};
    for (int i = 0; i < 9; ++i) {
        uchar4 top = v(strokes[i], 548), bottom = v(lower[i], 574);
        if (top.x < 225 || top.y < 185 || top.z > 130 ||
            bottom.x < 225 || bottom.y < 145 || bottom.z > 105) return 0;
    }
    return v(463, 548).x < 55 && v(488, 548).x < 55 && v(432, 560).x < 55 &&
           v(497, 560).x < 55 && v(552, 574).x < 55 && v(571, 574).x < 55;
}

extern "C" __global__ void hud(const uchar4* pixels, int w, int h, Scene* s) {
    s += blockIdx.y;
    View v{frame_pixels(pixels, w, h), w, h};
    __shared__ unsigned columns[128];
    int i = threadIdx.x;
    __shared__ bool results;
    __shared__ unsigned score[184];
    if (i == 0) {
        // The upper gold border can straddle rows after downscaling.
        uchar4 rim = v(372, 112);
        if (rim.x <= 180) rim = v(372, 113);
        results = v(361, 392).z > 205 && v(370, 548).z > 205 && v(478, 460).x < 85 &&
                  v(470, 557).x < 100 && rim.x > 180 && rim.z < 131 &&
                  (v(490, 545).z > 205 || record_banner(v));
        s->total_score = -1;
    }
    __syncthreads();
    if (results) {
        for (int j = i; j < 184; j += blockDim.x) {
            unsigned bits = 0;
            for (int y = 517; y <= 537; ++y) {
                int shear = __float2int_rn((527 - y) * 0.2f);
                uchar4 p = v(388 + j + shear, y);
                if (p.x > 155 && p.y > 83 && p.z < 128 && p.x > p.z + 50) bits |= 1u << (y - 517);
            }
            score[j] = bits;
        }
        __syncthreads();
        if (i == 0) {
            s->hp = s->rush = s->fragments = -1;
            s->total_score = read_total(score);
            s->training_restart = s->total_score >= 0 && training_restart(v);
        }
        return;
    }
    bool metres = i < 46;
    int x = metres ? 299 + i : i < 82 ? 444 + i - 46 : 527 + i - 82;
    unsigned mask = 0;
    for (int y = metres ? 46 : 48; y < (metres ? 67 : 61); ++y) {
        uchar4 p = v(x, y);
        if (metres ? p.z > 188 : p.x < 90) mask |= 1u << (y - 46);
    }
    columns[i] = mask;
    __syncthreads();
    if (i == 0) s->metres = number(columns, 46, true);
    if (i == 1) s->gold = number(columns + 46, 36, false);
    if (i == 2) s->silver = number(columns + 82, 36, false);
    if (i != 32) return;
    s->hp = s->rush = s->fragments = -1;
    // Check both white counter plates and the gold icon. Uniform flashes,
    // menus and incompatible layouts must not produce a gameplay scene.
    uchar4 badge = v(425, 53);
    if (v(484, 53).z < 175 || v(565, 53).z < 175 || v(464, 45).z < 175 || badge.x < 118 ||
        badge.x < badge.z + 55 || v(481, 41).y > 100) {
        s->menu = event_menu(v);
        return;
    }
    int fragments = 0;
    for (int tile = 0; tile < 4; ++tile) {
        int blue = 0;
        for (int j = 0; j < 13; j += 2)
            for (int k = 0; k < 13; k += 2) {
                uchar4 p = v(635 + (tile % 2) * 14 + k, 96 + (tile / 2) * 13 + j);
                blue += p.z > 135 && p.z > p.x + 62;
            }
        fragments += blue > 12;
    }
    int hp = 0, boost = 0, dark = 0;
    for (int x = 334; x < 626; ++x) {
        uchar4 p = v(x, 108);
        // Sample across the slanted left edge. A detached flash or an
        // isolated red line on the backdrop cannot start a health bar.
        if (x - 334 <= hp + 1) {
            int fill = 0;
            for (int dy = -2; dy <= 2; dy += 2) {
                uchar4 q = v(x, 108 + dy);
                bool blue = q.z > 183 && q.y > 85 && q.x < 32;
                bool orange = q.x > 205 && q.y >= 90 && q.y <= 155 && q.z < 40;
                bool red = q.x > 195 && q.y < 58 && q.z < 56;
                fill += blue || orange || red;
            }
            hp += fill >= 2;
        }
        dark += p.x < 48 && p.y < 42 && p.z < 50;
        boost += p.z > 180 && p.y > 105 && p.x >= 32 && p.x < 155;
    }
    s->fragments = fragments;
    if (boost > 12 || (!fragments && v(320, 108).y > 215)) {
        s->rush = min(100, (boost * 100 + 139) / 279);
        s->fragments = 4;
    } else if (hp > 0 || dark >= 285) {
        s->hp = (hp * 100 + 146) / 292;
    }
}
