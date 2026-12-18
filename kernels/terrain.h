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
};
static_assert(sizeof(Scene) == 3132);

// Scratch space stays on the device.
constexpr int LEFT = 209, RIGHT = 751, TOP = 194, BOTTOM = 602;
constexpr int WIDTH = RIGHT - LEFT, CELLS = WIDTH * (BOTTOM - TOP);
struct Cell { int kind, parent, count, l, t, r, b; };
