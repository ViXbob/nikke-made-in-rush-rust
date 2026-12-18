#pragma once

// Coordinates in normalized RGBA pixels. The right edge is exclusive.
struct Edge { int left, right, y, support; };
static_assert(sizeof(Edge) == 16);
