// Auto-generated static map knowledge for RA Arena season 2 maps.
// Coordinates are observation cells (engine cells, same frame as terrain/neutralBuildings/orders).
// w,h are the observation-grid coordinate bounds derived from IsoMapPack5 max rx,ry + 1;
// mapInfoW,mapInfoH are the matchInfo.map.width/height metadata values (rotated map rectangle).
#pragma once
#include <cstddef>
#include <string_view>

namespace kst {
struct Spawn { int x; int y; };
struct Point { int x; int y; };
struct OreCluster { int x; int y; int radius; int cells; int distSpawn0; int distSpawn1; };
struct MapInfo {
    const char* name;
    const char* mode;
    int w;
    int h;
    int mapInfoW;
    int mapInfoH;
    Spawn spawns[2];
    OreCluster ore[6];
    int oreCount;
    OreCluster gems[4];
    int gemCount;
    Point derricks[8];
    int derrickCount;
    int nearestDerrick[2];
    int nearestDerrickDist[2];
    int derrickOrder[2][8];
    bool separateIslands;
    Point nearestWater[2];
    int nearestWaterDist[2];
    Point nearestCoast[2];
    int nearestCoastDist[2];
    Point navalYard[2][4];
    int navalYardCount[2];
    Point islandMin[2];
    Point islandMax[2];
};

// ---- XMP32S8 (battle) ----
inline constexpr MapInfo kMap_XMP32S8 = {
    "XMP32S8", "battle", 200, 200, 90, 110,
    {{39, 82}, {88, 34}},
    { // ore clusters
        {56, 89, 10, 136, 18, 64},
        {85, 56, 10, 131, 53, 22},
        {123, 47, 12, 118, 91, 37},
        {57, 59, 9, 116, 29, 40},
        {123, 97, 10, 103, 85, 72},
        {160, 82, 16, 101, 121, 87},
    },
    6,
    { // gem clusters
        {93, 89, 8, 128, 54, 56},
        {27, 92, 6, 28, 16, 84},
        {99, 26, 7, 27, 82, 14},
        {164, 107, 4, 26, 127, 105},
    },
    4,
    { // CAOILD derricks
    },
    0,
    {-1, -1},
    {-1, -1},
    {
        {-1, -1, -1, -1, -1, -1, -1, -1},
        {-1, -1, -1, -1, -1, -1, -1, -1},
    },
    false,
    {{0, 0}, {0, 0}},
    {-1, -1},
    {{0, 0}, {0, 0}},
    {-1, -1},
    {{{0, 0}, {0, 0}, {0, 0}, {0, 0}}, {{0, 0}, {0, 0}, {0, 0}, {0, 0}}},
    {0, 0},
    {{0, 0}, {0, 0}},
    {{0, 0}, {0, 0}},
};

// ---- TOUROFEGYPT (meatgrind) ----
inline constexpr MapInfo kMap_TOUROFEGYPT = {
    "TOUROFEGYPT", "meatgrind", 132, 132, 65, 67,
    {{22, 72}, {41, 91}},
    { // ore clusters
        {76, 77, 9, 127, 55, 38},
        {56, 51, 10, 121, 40, 43},
        {29, 84, 8, 114, 14, 14},
        {84, 29, 8, 94, 76, 76},
        {49, 104, 9, 89, 42, 15},
        {102, 48, 7, 89, 84, 75},
    },
    6,
    { // gem clusters
        {43, 67, 4, 30, 21, 24},
        {68, 39, 4, 28, 57, 59},
        {94, 63, 4, 28, 73, 60},
        {63, 91, 3, 26, 45, 22},
    },
    4,
    { // CAOILD derricks
    },
    0,
    {-1, -1},
    {-1, -1},
    {
        {-1, -1, -1, -1, -1, -1, -1, -1},
        {-1, -1, -1, -1, -1, -1, -1, -1},
    },
    false,
    {{0, 0}, {0, 0}},
    {-1, -1},
    {{0, 0}, {0, 0}},
    {-1, -1},
    {{{0, 0}, {0, 0}, {0, 0}, {0, 0}}, {{0, 0}, {0, 0}, {0, 0}, {0, 0}}},
    {0, 0},
    {{0, 0}, {0, 0}},
    {{0, 0}, {0, 0}},
};

// ---- XTsunami (navalwar) ----
inline constexpr MapInfo kMap_XTsunami = {
    "XTsunami", "navalwar", 193, 193, 94, 99,
    {{56, 99}, {100, 58}},
    { // ore clusters
        {62, 83, 10, 155, 17, 46},
        {99, 47, 8, 94, 68, 11},
        {144, 86, 7, 89, 89, 52},
        {118, 134, 7, 81, 71, 78},
        {93, 136, 7, 78, 53, 78},
        {96, 66, 8, 77, 52, 9},
    },
    6,
    { // gem clusters
    },
    0,
    { // CAOILD derricks
        {100, 149},
        {50, 106},
        {86, 49},
        {143, 93},
        {84, 52},
        {51, 109},
        {83, 136},
        {145, 96},
    },
    8,
    {1, 2},
    {9, 17},
    {
        {1, 5, 6, 4, 2, 0, 3, 7},
        {2, 4, 3, 7, 1, 5, 6, 0},
    },
    true,
    {{60, 113}, {109, 49}},
    {15, 13},
    {{60, 113}, {109, 49}},
    {15, 13},
    {
        {{60, 113}, {42, 85}, {49, 115}, {43, 114}},
        {{109, 46}, {87, 68}, {107, 40}, {90, 74}},
    },
    {4, 4},
    {
        {34, 71},
        {80, 27},
    },
    {
        {85, 115},
        {121, 80},
    },
};

// ---- XMP10S4 (megawealth) ----
inline constexpr MapInfo kMap_XMP10S4 = {
    "XMP10S4", "megawealth", 164, 164, 79, 85,
    {{125, 81}, {84, 40}},
    { // ore clusters
        {114, 72, 8, 84, 14, 44},
        {56, 90, 7, 75, 70, 58},
        {89, 52, 7, 75, 46, 13},
        {73, 113, 6, 71, 61, 74},
    },
    4,
    { // gem clusters
        {77, 135, 9, 62, 72, 95},
        {30, 84, 8, 58, 95, 70},
        {80, 30, 8, 53, 68, 11},
        {135, 77, 6, 38, 10, 63},
    },
    4,
    { // CAOILD derricks
        {72, 73},
        {78, 72},
        {112, 51},
        {96, 95},
        {56, 116},
        {71, 79},
        {90, 96},
        {97, 90},
    },
    8,
    {7, 2},
    {29, 30},
    {
        {7, 3, 2, 6, 1, 0, 5, 4},
        {2, 1, 0, 5, 7, 3, 6, 4},
    },
    false,
    {{0, 0}, {0, 0}},
    {-1, -1},
    {{0, 0}, {0, 0}},
    {-1, -1},
    {{{0, 0}, {0, 0}, {0, 0}, {0, 0}}, {{0, 0}, {0, 0}, {0, 0}, {0, 0}}},
    {0, 0},
    {{0, 0}, {0, 0}},
    {{0, 0}, {0, 0}},
};

inline constexpr const MapInfo* kMaps[] = {
    &kMap_XMP32S8,
    &kMap_TOUROFEGYPT,
    &kMap_XTsunami,
    &kMap_XMP10S4,
};
inline constexpr std::size_t kMapCount = sizeof(kMaps) / sizeof(kMaps[0]);

inline const MapInfo* map_info(std::string_view name) {
    for (std::size_t i = 0; i < kMapCount; ++i) {
        if (name == kMaps[i]->name) return kMaps[i];
        // also accept filename with .MAP and common Chinese/alias names
    }
    if (name == "XMP32S8.MAP") return &kMap_XMP32S8;
    if (name == "TOUROFEGYPT.MAP") return &kMap_TOUROFEGYPT;
    if (name == "XTsunami.MAP") return &kMap_XTsunami;
    if (name == "XMP10S4.MAP") return &kMap_XMP10S4;
    return nullptr;
}

} // namespace kst
