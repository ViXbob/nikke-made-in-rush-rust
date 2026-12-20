#pragma once

// Coordinates in normalized RGBA pixels. The right edge is exclusive.
struct Edge { int left, right, y, support; };
static_assert(sizeof(Edge) == 16);

// Shared with src/vision.rs. Phase 2 works on a centered 960 x 740
// coordinate system. Rust converts boxes to normalized image coordinates.
enum Kind {
    PLAYER = 1, FEET, FLOOR, GAP, LASER, ANCHOR, HOOK,
    GOLD, SILVER, FRAGMENT, SHIELD, MAGNET, BUBBLE, OBSTACLE, CHOCOLATE, HEALING, KIND_COUNT
};
struct Mark { int kind, left, top, right, bottom, quality; };
struct Scene {
    Edge edge;
    int hp, rush, fragments, metres, gold, silver, total_score, training_restart, menu, count, overflow;
    Mark marks[128];
    // Pre-revision readings retained to verify historical frames.csv.
    int legacy_gold, legacy_silver;
};
static_assert(sizeof(Scene) == 3140);

// Scratch space stays on the device.
constexpr int LEFT = 209, RIGHT = 751, TOP = 194, BOTTOM = 602;
constexpr int WIDTH = RIGHT - LEFT, CELLS = WIDTH * (BOTTOM - TOP);
struct Cell { int kind, parent, count, l, t, r, b; };

// The search is limited to the lower platform rim.
#ifdef __CUDACC__
#define RUSH_HD __host__ __device__
#else
#define RUSH_HD
#endif
RUSH_HD constexpr int first_row(int h) { return h * 77 / 100; }
RUSH_HD constexpr int end_row(int h) { return h * 81 / 100; }
#undef RUSH_HD

constexpr int POSE_ROWS = BOTTOM - TOP;
struct PoseRow {
    int face, face_x, cyan, hair, hair_x, skin, skin_x, green, eyes;
    int ears, healing, healing_x;
};
